//! `camerata-ai-detect`: deterministic AI detection for stack detection (#370, #723). Does this
//! file show that the repo builds on a model API, and where?
//!
//! A leaf crate with no camerata dependency, no file system, network, clock or async runtime: it
//! gets one file's path and text and returns the evidence in it. It is its own crate so that a
//! mutation run rebuilds this code alone instead of the whole server (docs/MUTATION_TESTING.md).
//! The server's stack detection (`camerata_server::onboard::detect_stack`) calls [`ai_signals`]
//! for every file it reads, sets the `AI app` framework label (and so the `ai-app` domain) when a
//! file gives any signal and keeps the signals in `RepoStack::ai_signals` for the "Found in" line
//! of the inspection setup. The server re-exports [`AiSignal`] and [`AiSignalKind`].
//!
//! Three kinds of evidence count. Each piece of evidence is returned as an [`AiSignal`] (file,
//! library and kind):
//!
//! 1. **A dependency file names an AI library** (#370): model SDKs, agent frameworks, vector
//!    stores, Hugging Face libraries and the MCP SDKs. Names are matched exactly (or by a stated
//!    prefix) after the file is parsed, never as substrings, so `openai-notes`, a keyword, a
//!    comment and a `[source] name` do not arm it. Every dependency file named here reaches this
//!    crate in a real inspection: the server's file reader admits `package.json`,
//!    `requirements*.txt`, `pyproject.toml`, `Cargo.toml`, `pom.xml`, `build.gradle`,
//!    `build.gradle.kts` and `deno.json`, and names the others (`Pipfile`, `go.mod`, `Gemfile`,
//!    `build.sbt`, `deno.jsonc`, the .NET project files and `Directory.Packages.props`, which the
//!    inspection does not read) in `ExtractedRepo::ai_detection_only`, which stack detection opens
//!    for this crate alone (`detect_stack_with_ai_manifests`; never inspected, billed or counted).
//!    [`is_dependency_file`] is how the reader knows which files those are.
//! 2. **A Deno import names a model SDK** (#723): an `npm:`, `jsr:` or CDN URL specifier in
//!    source, or in `deno.json` and import maps, where there is no `package.json` entry.
//! 3. **Code calls a known model provider host** (#723): a string literal in source holds the host
//!    of an API in the reviewed provider table. Comments and documentation never count.
//!
//! The AI call map (`camerata_checks::model_calls`, #723) reads the same tables, so what arms the
//! domain is what the map lists: [`provider_host_of`] gives a literal's host with the provider
//! that runs it, [`may_name_provider_host`] is the quick filter before a file is parsed and
//! [`jsr_npm_name`] gives the npm name of the SDK a `jsr:` import binds.
//!
//! Every file counts, test files and fixtures included: a host in a test file and an AI library in
//! a fixture's `package.json` both arm the family, because detection does not judge what a file is
//! for (#370 does not exempt tests, and a false arm costs a few rules that find nothing). A
//! lockfile never arms it, and a Gradle version catalog is not read.
//!
//! Nothing here reads a model, the network or the clock: the same file always gives the same
//! answer. A model reached through a proxy host this crate cannot recognize is NOT detected; that
//! gap belongs in the AI coverage statement.

#![forbid(unsafe_code)]

pub mod toml_guard;

use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

/// One piece of evidence that a repo builds on a model API, as stack detection found it. The
/// inspection setup turns these into the "Found in" line under the `AI app` chip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AiSignal {
    /// The repo-relative path of the file the evidence is in.
    pub file: String,
    /// What the file names: the library for a dependency (`openai` or `dev.langchain4j`), the
    /// import specifier without its version for an import (`npm:openai` or `esm.sh/openai`) or
    /// the host for a provider call (`api.openai.com`).
    pub library: String,
    pub kind: AiSignalKind,
}

/// The kind of an [`AiSignal`]. The order of the variants is the order the signals are listed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum AiSignalKind {
    /// A runtime (or peer or optional) dependency in a dependency file.
    Dependency,
    /// A dependency only for development (`devDependencies`, `[dev-packages]`, a Python
    /// dependency group or Poetry group, `[dev-dependencies]`). It arms the family all the same
    /// (owner default, 2026-11-27); the line says so.
    DevDependency,
    /// An `npm:`, `jsr:`, CDN or `deno.land/x` import specifier in source or a Deno config.
    DenoImport,
    /// A string literal in source naming a host from the reviewed provider table.
    ProviderHost,
    /// Something else that shows a model is used: the key of an app builder's model gateway
    /// ([`GATEWAY_KEYS`]), or an address that ends like a model API's on a host the table does not
    /// know ([`looks_like_model_call`]).
    ModelService,
}

/// One library (or specifier or host) found in a file, with its kind.
type Found = (String, AiSignalKind);

/// Every piece of AI evidence in the file at `path` (repo-relative). `file` is its basename and
/// `lc` is `content` lowercased, which the server's stack detection already computed for its
/// other detectors. Empty when the file shows no AI use. Signals come in the order the file gives
/// them; the caller orders and deduplicates the whole repo's list.
pub fn ai_signals(path: &str, file: &str, content: &str, lc: &str) -> Vec<AiSignal> {
    let found = match dependency_parser(file) {
        Some(parse) => parse(content, lc),
        None => match source_syntax(path) {
            Some(syntax) => source_file(content, lc, syntax),
            None => Vec::new(),
        },
    };
    found
        .into_iter()
        .map(|(library, kind)| AiSignal {
            file: path.to_string(),
            library,
            kind,
        })
        .collect()
}

/// The parser of a dependency file: its text, then the text lowercased.
type Parser = fn(&str, &str) -> Vec<Found>;

/// The parser for the dependency file named `file` (a basename), or `None` for any other file.
/// The one list of the dependency files this crate reads: the file reader asks it, through
/// [`is_dependency_file`], which files to name for AI detection.
fn dependency_parser(file: &str) -> Option<Parser> {
    let parser: Parser = match file {
        "package.json" => |c, _| package_json(c),
        "Pipfile" => |c, _| pipfile(c),
        "pyproject.toml" => |c, _| pyproject(c),
        "go.mod" => |c, _| go_mod(c),
        "Cargo.toml" => |c, _| cargo_toml(c),
        "pom.xml" => |_, lc| pom_xml(lc),
        "build.gradle" | "build.gradle.kts" | "build.sbt" => |c, _| gradle(c),
        "Gemfile" => |c, _| gemfile(c),
        "Directory.Packages.props" => |c, _| dotnet_project(c),
        "deno.json" | "deno.jsonc" | "import_map.json" | "import-map.json" => |c, _| deno_config(c),
        _ if file.starts_with("requirements") && file.ends_with(".txt") => |c, _| requirements(c),
        _ if file.ends_with(".csproj")
            || file.ends_with(".fsproj")
            || file.ends_with(".vbproj") =>
        {
            |c, _| dotnet_project(c)
        }
        _ => return None,
    };
    Some(parser)
}

/// Whether `file` (a basename) is a dependency file this crate parses.
pub fn is_dependency_file(file: &str) -> bool {
    dependency_parser(file).is_some()
}

// ── The reviewed lists ──────────────────────────────────────────────────────────────────────

/// npm package names (exact). The same list serves `npm:`/`jsr:`/CDN specifiers in Deno code.
pub(crate) const NPM_EXACT: &[&str] = &[
    // Model SDKs.
    "openai",
    "@tanstack/ai", // its adapters are in `NPM_PREFIXES`
    "@anthropic-ai/sdk",
    "ai", // the Vercel AI SDK
    "@google/generative-ai",
    "@google/genai",
    "@mistralai/mistralai",
    // Agent frameworks.
    "langchain",
    "llamaindex",
    // Vector stores.
    "@pinecone-database/pinecone",
    "chromadb",
    "pgvector",
    "weaviate-client",
    "weaviate-ts-client",
    "@qdrant/js-client-rest",
    // Hugging Face.
    "@xenova/transformers",
    // Model Context Protocol.
    "@modelcontextprotocol/sdk",
];

/// npm scopes whose every package counts.
pub(crate) const NPM_SCOPES: &[&str] = &["@langchain/", "@huggingface/"];

/// The starts of npm package names in a scope that also holds other packages: TanStack AI's
/// adapters and hooks (https://tanstack.com/ai/latest/docs/adapters/lovable, opened 2026-12-22).
pub(crate) const NPM_PREFIXES: &[&str] = &["@tanstack/ai-"];

/// JSR package names (exact) that differ from the npm name of the same SDK. A `jsr:` specifier
/// arms when its name is here or is a scoped name from the npm lists (JSR names are always
/// scoped; the SDKs that publish to both under one scope, such as `@anthropic-ai/sdk` and the
/// `@langchain/` packages, keep the npm name).
pub(crate) const JSR_PACKAGES: &[(&str, &str)] = &[
    // OpenAI's official Deno and JSR package (the npm package is `openai`).
    ("@openai/openai", "openai"),
];

/// The npm name of the SDK a JSR-only package name publishes (`@openai/openai` is `openai`), or
/// `None` for any other name. The AI call map (#723) binds a `jsr:` import of it as that SDK.
pub fn jsr_npm_name(jsr: &str) -> Option<&'static str> {
    JSR_PACKAGES
        .iter()
        .find(|(name, _)| *name == jsr)
        .map(|(_, npm)| *npm)
}

/// Python distribution names, normalized (lowercase, `-` for `_` and `.`), exact.
pub(crate) const PYTHON_EXACT: &[&str] = &[
    "openai",
    "anthropic",
    "google-generativeai",
    "google-genai",
    "mistralai",
    "langchain",
    "llama-index",
    "crewai",
    "autogen",
    "pyautogen",
    "autogen-agentchat",
    "pinecone",
    "pinecone-client",
    "pgvector",
    "chromadb",
    "weaviate-client",
    "qdrant-client",
    "transformers",
    "mcp",
];

/// Python name prefixes: `langchain-openai`, `llama-index-core`, `autogen-ext` and the like.
pub(crate) const PYTHON_PREFIXES: &[&str] = &["langchain-", "llama-index-", "autogen-"];

/// Go module paths. A require line arms when its path equals one of these or sits below it.
pub(crate) const GO_MODULES: &[&str] = &[
    "github.com/openai/openai-go",
    "github.com/sashabaranov/go-openai",
    "github.com/anthropics/anthropic-sdk-go",
    "github.com/google/generative-ai-go",
    "google.golang.org/genai",
    "github.com/tmc/langchaingo",
    "github.com/pinecone-io/go-pinecone",
    "github.com/pgvector/pgvector-go",
    "github.com/weaviate/weaviate-go-client",
    "github.com/qdrant/go-client",
    "github.com/modelcontextprotocol/go-sdk",
    "github.com/mark3labs/mcp-go",
];

/// Cargo crate names (exact, with `_` read as `-`).
pub(crate) const CRATES: &[&str] = &[
    "async-openai",
    "openai-api-rs",
    "anthropic",
    "misanthropy",
    "genai",
    "rig-core",
    "langchain-rust",
    "llm-chain",
    "ollama-rs",
    "qdrant-client",
    "pgvector",
    "pinecone-sdk",
    "rmcp",
    "hf-hub",
    "candle-transformers",
];

/// JVM coordinates: `(groupId, artifactId prefix)`. An empty artifact prefix means the whole
/// group counts.
pub(crate) const JVM_COORDINATES: &[(&str, &str)] = &[
    ("com.openai", ""),
    ("com.anthropic", ""),
    ("dev.langchain4j", ""),
    ("org.springframework.ai", ""),
    ("io.modelcontextprotocol.sdk", ""),
    ("com.google.genai", ""),
    ("com.google.cloud", "google-cloud-vertexai"),
    ("com.theokanning.openai-gpt3-java", ""),
    ("io.pinecone", ""),
    ("io.weaviate", ""),
    ("io.qdrant", ""),
    ("com.pgvector", ""),
];

/// NuGet package ids (lowercase). A reference arms when its id equals one of these or sits
/// below it (`microsoft.semantickernel.connectors.openai` is below `microsoft.semantickernel`).
pub(crate) const NUGET_PACKAGES: &[&str] = &[
    "openai",
    "azure.ai.openai",
    "anthropic",
    "anthropic.sdk",
    "betalgo.openai",
    "mistral.sdk",
    "mscc.generativeai",
    "microsoft.semantickernel",
    "microsoft.extensions.ai",
    "langchain",
    "modelcontextprotocol",
    "pinecone.client",
    "qdrant.client",
    "pgvector",
    "weaviate.client",
];

/// RubyGems names (exact).
pub(crate) const GEMS: &[&str] = &[
    "ruby-openai",
    "openai",
    "anthropic",
    "langchainrb",
    "ruby_llm",
    "pinecone",
    "qdrant-ruby",
    "weaviate-ruby",
    "mcp",
    "gemini-ai",
    "informers",
    "chroma-db",
];

// ── Dependency files ────────────────────────────────────────────────────────────────────────

fn npm_name_is_ai(name: &str) -> bool {
    NPM_EXACT.contains(&name)
        || NPM_SCOPES
            .iter()
            .chain(NPM_PREFIXES)
            .any(|start| name.starts_with(start))
}

/// `package.json`: a key of `dependencies`, `devDependencies`, `peerDependencies` or
/// `optionalDependencies`, or an `npm:` alias value there. Parsed as JSON, so a package name,
/// keyword, script or description never counts. Only `devDependencies` is a dev dependency.
fn package_json(content: &str) -> Vec<Found> {
    let Ok(root) =
        serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}'))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (section, kind) in [
        ("dependencies", AiSignalKind::Dependency),
        ("devDependencies", AiSignalKind::DevDependency),
        ("peerDependencies", AiSignalKind::Dependency),
        ("optionalDependencies", AiSignalKind::Dependency),
    ] {
        let Some(deps) = root.get(section).and_then(serde_json::Value::as_object) else {
            continue;
        };
        for (name, spec) in deps {
            if npm_name_is_ai(name) {
                out.push((name.clone(), kind));
            } else if let Some(import) = spec.as_str().and_then(ai_import) {
                out.push((import.package, kind));
            }
        }
    }
    out
}

/// The distribution name at the start of a requirement string (`openai[extra]>=1; marker`),
/// normalized per PEP 503.
fn python_requirement_name(requirement: &str) -> String {
    let requirement = requirement.trim();
    let end = requirement
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
        .unwrap_or(requirement.len());
    // `name @ https://...` is a direct reference with a real name. An option line (`-r x.txt`)
    // or an empty line gives a "name" no list holds, so it needs no case of its own.
    requirement[..end]
        .to_ascii_lowercase()
        .replace(['_', '.'], "-")
}

fn python_name_is_ai(normalized: &str) -> bool {
    PYTHON_EXACT.contains(&normalized) || PYTHON_PREFIXES.iter().any(|p| normalized.starts_with(p))
}

/// The normalized name of an AI requirement, or `None`.
fn python_ai_requirement(requirement: &str) -> Option<String> {
    Some(python_requirement_name(requirement)).filter(|n| python_name_is_ai(n))
}

/// `requirements*.txt`: one requirement per line; `#` starts a comment, option lines start `-`.
fn requirements(content: &str) -> Vec<Found> {
    content
        .lines()
        .filter_map(|line| {
            // Everything from the first `#` on is a comment.
            let end = line.bytes().position(|b| b == b'#').unwrap_or(line.len());
            python_ai_requirement(&line[..end])
        })
        .map(|name| (name, AiSignalKind::Dependency))
        .collect()
}

/// `Pipfile`: a key under `[packages]` or (a dev dependency) `[dev-packages]`.
fn pipfile(content: &str) -> Vec<Found> {
    let mut section = None;
    let mut out = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = match line {
                "[packages]" => Some(AiSignalKind::Dependency),
                "[dev-packages]" => Some(AiSignalKind::DevDependency),
                _ => None,
            };
            continue;
        }
        let Some(kind) = section else {
            continue;
        };
        if let Some((key, _)) = line.split_once('=') {
            if let Some(name) = python_ai_requirement(key.trim().trim_matches('"')) {
                out.push((name, kind));
            }
        }
    }
    out
}

/// `pyproject.toml`: `[project] dependencies` and `[project.optional-dependencies]` (runtime
/// extras), and as dev dependencies `[dependency-groups]`, `[tool.uv] dev-dependencies`, Poetry's
/// legacy `dev-dependencies` and its `group.*` tables. Poetry's main `dependencies` table is
/// runtime.
fn pyproject(content: &str) -> Vec<Found> {
    // Behind the depth check (#990): a manifest nested too deep to parse safely gives nothing
    // here, and the server's file walk lists it as not read.
    let Ok(root) = crate::toml_guard::parse_table(content) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut requirement_array = |value: Option<&toml::Value>, kind: AiSignalKind| {
        let items = value.and_then(toml::Value::as_array).into_iter().flatten();
        for name in items
            .filter_map(toml::Value::as_str)
            .filter_map(python_ai_requirement)
        {
            out.push((name, kind));
        }
    };
    let tables = |value: Option<&toml::Value>| -> Vec<toml::Value> {
        value
            .and_then(toml::Value::as_table)
            .map(|t| t.values().cloned().collect())
            .unwrap_or_default()
    };
    let project = root.get("project");
    let tool = root.get("tool");
    requirement_array(
        project.and_then(|p| p.get("dependencies")),
        AiSignalKind::Dependency,
    );
    for extra in tables(project.and_then(|p| p.get("optional-dependencies"))) {
        requirement_array(Some(&extra), AiSignalKind::Dependency);
    }
    for group in tables(root.get("dependency-groups")) {
        requirement_array(Some(&group), AiSignalKind::DevDependency);
    }
    requirement_array(
        tool.and_then(|t| t.get("uv"))
            .and_then(|u| u.get("dev-dependencies")),
        AiSignalKind::DevDependency,
    );
    let poetry = tool.and_then(|t| t.get("poetry"));
    let mut poetry_tables = vec![(
        poetry.and_then(|p| p.get("dependencies")).cloned(),
        AiSignalKind::Dependency,
    )];
    poetry_tables.push((
        poetry.and_then(|p| p.get("dev-dependencies")).cloned(),
        AiSignalKind::DevDependency,
    ));
    for group in tables(poetry.and_then(|p| p.get("group"))) {
        poetry_tables.push((
            group.get("dependencies").cloned(),
            AiSignalKind::DevDependency,
        ));
    }
    for (table, kind) in poetry_tables {
        let keys = table
            .as_ref()
            .and_then(toml::Value::as_table)
            .map(|t| t.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for name in keys.iter().filter_map(|k| python_ai_requirement(k)) {
            out.push((name, kind));
        }
    }
    out
}

/// `go.mod`: a direct `require` (single line or block). Comments and `// indirect` lines
/// (transitive, not a choice this repo made) do not count.
fn go_mod(content: &str) -> Vec<Found> {
    let mut in_block = false;
    let mut out = Vec::new();
    for raw in content.lines() {
        let line = raw.trim();
        let entry = if in_block {
            if line.starts_with(')') {
                in_block = false;
                continue;
            }
            line
        } else if let Some(rest) = line.strip_prefix("require") {
            let rest = rest.trim();
            if rest.starts_with('(') {
                in_block = true;
                continue;
            }
            rest
        } else {
            continue;
        };
        if let Some(module) = go_ai_require(entry) {
            out.push((module, AiSignalKind::Dependency));
        }
    }
    out
}

/// The module path of a require entry that names an AI module, or `None`.
fn go_ai_require(entry: &str) -> Option<String> {
    // A commented-out line needs no case: its first word is `//`, which names no module.
    if entry.contains("// indirect") {
        return None;
    }
    let path = entry.split_whitespace().next().unwrap_or("");
    GO_MODULES
        .iter()
        .any(|module| {
            path == *module
                || path
                    .strip_prefix(module)
                    .is_some_and(|r| r.starts_with('/'))
        })
        .then(|| path.to_string())
}

/// `Cargo.toml`: a crate under any `dependencies` table (normal, dev, build, workspace and
/// target-specific), by its key or its `package = "..."` rename. `dev-dependencies` are dev
/// dependencies; build dependencies are not.
fn cargo_toml(content: &str) -> Vec<Found> {
    // Behind the depth check (#990): a manifest nested too deep to parse safely gives nothing
    // here, and the server's file walk lists it as not read.
    let Ok(root) = crate::toml_guard::parse_table(content) else {
        return Vec::new();
    };
    fn crate_is_ai(name: &str) -> bool {
        let name = name.to_ascii_lowercase().replace('_', "-");
        CRATES.contains(&name.as_str())
    }
    fn table(table: Option<&toml::Value>, kind: AiSignalKind, out: &mut Vec<Found>) {
        let Some(table) = table.and_then(toml::Value::as_table) else {
            return;
        };
        for (key, spec) in table {
            let renamed = spec.get("package").and_then(toml::Value::as_str);
            if crate_is_ai(key) {
                out.push((key.clone(), kind));
            } else if let Some(package) = renamed.filter(|p| crate_is_ai(p)) {
                out.push((package.to_string(), kind));
            }
        }
    }
    fn sections(parent: &toml::Table, out: &mut Vec<Found>) {
        table(parent.get("dependencies"), AiSignalKind::Dependency, out);
        table(
            parent.get("dev-dependencies"),
            AiSignalKind::DevDependency,
            out,
        );
        table(
            parent.get("build-dependencies"),
            AiSignalKind::Dependency,
            out,
        );
    }
    let mut out = Vec::new();
    sections(&root, &mut out);
    table(
        root.get("workspace").and_then(|w| w.get("dependencies")),
        AiSignalKind::Dependency,
        &mut out,
    );
    if let Some(targets) = root.get("target").and_then(toml::Value::as_table) {
        for target in targets.values().filter_map(toml::Value::as_table) {
            sections(target, &mut out);
        }
    }
    out
}

/// Remove `<!-- ... -->` comments (an unclosed one removes the rest).
fn strip_xml_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// How a JVM coordinate from [`JVM_COORDINATES`] is shown: the group, or `group:artifact` when
/// the row names an artifact prefix.
fn jvm_coordinate((group, artifact): &(&str, &str)) -> String {
    if artifact.is_empty() {
        (*group).to_string()
    } else {
        format!("{group}:{artifact}")
    }
}

/// `pom.xml` (`lc` is the lowercased file): a `<groupId>` (and, where the table names one, an
/// `<artifactId>` prefix) from [`JVM_COORDINATES`], outside comments.
fn pom_xml(lc: &str) -> Vec<Found> {
    let compact: String = strip_xml_comments(lc)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    JVM_COORDINATES
        .iter()
        .filter(|(group, artifact)| {
            let needle = if artifact.is_empty() {
                format!("<groupid>{group}</groupid>")
            } else {
                format!("<groupid>{group}</groupid><artifactid>{artifact}")
            };
            compact.contains(&needle)
        })
        .map(|row| (jvm_coordinate(row), AiSignalKind::Dependency))
        .collect()
}

/// Gradle (Groovy and Kotlin) and sbt: a quoted `group:artifact` coordinate (sbt: `"group" %`)
/// outside whole-line `//` comments and `/* */` blocks. Gradle version catalogs
/// (`gradle/libs.versions.toml`) are not read.
fn gradle(content: &str) -> Vec<Found> {
    let mut text = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find("/*") {
        text.push_str(&rest[..start]);
        match rest[start..].find("*/") {
            Some(end) => rest = &rest[start + end + 2..],
            None => {
                rest = "";
                break;
            }
        }
    }
    text.push_str(rest);
    let code: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase();
    JVM_COORDINATES
        .iter()
        .filter(|(group, artifact)| {
            ['"', '\''].iter().any(|q| {
                code.contains(&format!("{q}{group}:{artifact}"))
                    || (artifact.is_empty() && code.contains(&format!("{q}{group}{q} %")))
            })
        })
        .map(|row| (jvm_coordinate(row), AiSignalKind::Dependency))
        .collect()
}

/// `.csproj`, `.fsproj`, `.vbproj` and `Directory.Packages.props`: a `PackageReference` or
/// `PackageVersion` whose id is in [`NUGET_PACKAGES`] (matched without case, shown as written).
fn dotnet_project(content: &str) -> Vec<Found> {
    // Lowercasing ASCII keeps every byte offset, so a match in `lc` slices `text` at the same
    // place and the id is shown with its own case.
    let text = strip_xml_comments(content);
    let lc = text.to_ascii_lowercase();
    let mut out = Vec::new();
    for tag in ["<packagereference", "<packageversion"] {
        for (at, _) in lc.match_indices(tag) {
            let end = lc[at..].find('>').map_or(lc.len(), |i| at + i);
            for attr in ["include=\"", "update=\""] {
                let Some(i) = lc[at..end].find(attr) else {
                    continue;
                };
                let start = at + i + attr.len();
                let stop = lc[start..end].find('"').map_or(end, |j| start + j);
                let id = &lc[start..stop];
                if NUGET_PACKAGES
                    .iter()
                    .any(|p| id == *p || id.strip_prefix(p).is_some_and(|r| r.starts_with('.')))
                {
                    out.push((text[start..stop].to_string(), AiSignalKind::Dependency));
                }
            }
        }
    }
    out
}

/// `Gemfile`: a `gem "name"` line, outside `#` comments.
fn gemfile(content: &str) -> Vec<Found> {
    content
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("gem")?.trim_start();
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let rest = &rest[1..];
            let name = &rest[..rest.find(quote)?];
            GEMS.contains(&name)
                .then(|| (name.to_string(), AiSignalKind::Dependency))
        })
        .collect()
}

// ── Deno imports (#723) ─────────────────────────────────────────────────────────────────────

/// The package name of an npm-style path (`openai@4.0.0/x`, `@anthropic-ai/sdk@0.3`): the scope
/// and name, without version or sub-path.
fn package_of(path: &str) -> &str {
    let path = path.trim_start_matches('/');
    let name_end = |from: usize| {
        path[from..]
            .find(['@', '/'])
            .map_or(path.len(), |i| from + i)
    };
    if path.starts_with('@') {
        match path.find('/') {
            Some(slash) => &path[..name_end(slash + 1)],
            None => path,
        }
    } else {
        &path[..name_end(0)]
    }
}

/// CDNs that serve npm packages by URL, as the URL prefix before the package name.
pub(crate) const NPM_CDNS: &[&str] = &[
    "https://esm.sh/",
    "https://cdn.esm.sh/",
    "https://cdn.skypack.dev/",
    "https://unpkg.com/",
    "https://cdn.jsdelivr.net/npm/",
    "https://ga.jspm.io/npm:",
];

/// An import specifier that names an AI library.
struct AiImport {
    /// The specifier as the "Found in" line shows it: scheme or CDN and package, no version
    /// (`npm:openai`, `jsr:@openai/openai`, `esm.sh/openai`, `deno.land/x/openai`).
    shown: String,
    /// The package name alone (`openai`).
    package: String,
}

/// Whether a `jsr:` package name is an AI SDK: a JSR-only name, or a scoped npm-list name.
fn jsr_name_is_ai(name: &str) -> bool {
    JSR_PACKAGES.iter().any(|(jsr, _)| *jsr == name)
        || (name.starts_with('@') && npm_name_is_ai(name))
}

/// The AI library an import specifier (`npm:openai@4`, `jsr:@scope/name`, a CDN or
/// `deno.land/x` URL) names, or `None` when it names none.
fn ai_import(spec: &str) -> Option<AiImport> {
    let spec = spec.trim();
    let found = |prefix: &str, package: &str, is_ai: bool| {
        is_ai.then(|| AiImport {
            shown: format!("{prefix}{package}"),
            package: package.to_string(),
        })
    };
    if let Some(rest) = spec.strip_prefix("npm:") {
        let package = package_of(rest);
        return found("npm:", package, npm_name_is_ai(package));
    }
    if let Some(rest) = spec.strip_prefix("jsr:") {
        let package = package_of(rest);
        return found("jsr:", package, jsr_name_is_ai(package));
    }
    if let Some(rest) = spec.strip_prefix("https://deno.land/x/") {
        // `ai` is a different project on deno.land; only the unambiguous names count there.
        let package = package_of(rest);
        return found(
            "deno.land/x/",
            package,
            package != "ai" && npm_name_is_ai(package),
        );
    }
    for cdn in NPM_CDNS {
        if let Some(mut rest) = spec.strip_prefix(cdn) {
            rest = rest.trim_start_matches('*');
            // esm.sh pins its build with a leading `/v135/` or `/stable/` segment.
            if let Some((first, after)) = rest.split_once('/') {
                let is_build = first == "stable"
                    || (first.len() > 1
                        && first.starts_with('v')
                        && first[1..].bytes().all(|b| b.is_ascii_digit()));
                if is_build {
                    rest = after.trim_start_matches('*');
                }
            }
            let package = package_of(rest);
            let shown_cdn = cdn.trim_start_matches("https://");
            return found(shown_cdn, package, npm_name_is_ai(package));
        }
    }
    None
}

/// `deno.json`, `deno.jsonc` and import maps: any string value that is an AI specifier. Read
/// with the comment-aware lexer, because Deno allows comments in `deno.jsonc`.
fn deno_config(content: &str) -> Vec<Found> {
    string_literals(content, JSONC)
        .iter()
        .filter_map(|s| ai_import(s))
        .map(|import| (import.shown, AiSignalKind::DenoImport))
        .collect()
}

// ── Source files: Deno imports and provider hosts (#723) ────────────────────────────────────

/// The comment and string rules of a language, enough to find string literals without reading
/// comments.
#[derive(Clone, Copy)]
struct Syntax {
    /// Line comment openers.
    line_comments: &'static [&'static str],
    /// `/* ... */` block comments.
    block_comments: bool,
    /// Whether `'` opens a string (JavaScript, Python, Ruby, PHP, Dart) or is a character
    /// literal or a lifetime (Rust, Go, Java, C#, Kotlin, C and C++).
    single_quote_strings: bool,
    /// Whether `"""` and `'''` open a block that is skipped (Python docstrings and prompts).
    triple_quote_blocks: bool,
}

const C_LIKE_SINGLE: Syntax = Syntax {
    line_comments: &["//"],
    block_comments: true,
    single_quote_strings: true,
    triple_quote_blocks: false,
};
const C_LIKE_CHAR: Syntax = Syntax {
    line_comments: &["//"],
    block_comments: true,
    single_quote_strings: false,
    triple_quote_blocks: false,
};
const PHP: Syntax = Syntax {
    line_comments: &["//", "#"],
    block_comments: true,
    single_quote_strings: true,
    triple_quote_blocks: false,
};
const HASH: Syntax = Syntax {
    line_comments: &["#"],
    block_comments: false,
    single_quote_strings: true,
    triple_quote_blocks: true,
};
const JSONC: Syntax = Syntax {
    line_comments: &["//"],
    block_comments: true,
    single_quote_strings: false,
    triple_quote_blocks: false,
};

/// The source languages whose string literals are searched, by file extension. Shell scripts,
/// notebooks, YAML and `.env` files are not (see the module docs).
fn source_syntax(path: &str) -> Option<Syntax> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" | "dart" => C_LIKE_SINGLE,
        "go" | "rs" | "java" | "kt" | "cs" | "swift" | "c" | "cpp" | "h" => C_LIKE_CHAR,
        "php" => PHP,
        "py" | "rb" => HASH,
        _ => return None,
    })
}

/// The index of the first `needle` in `bytes` at or after `from`.
fn find_bytes(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|at| from + at)
}

/// Every string literal in `src`, with comments removed. Strings end at an unescaped closing
/// quote, or at a newline for `"` and `'` (an unterminated string must not swallow the file);
/// a backtick string may span lines. Works on bytes: every delimiter is ASCII, so each slice cuts
/// on a character boundary, and a multi-byte character can never be split.
fn string_literals(src: &str, syntax: Syntax) -> Vec<String> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if syntax.block_comments && bytes[i..].starts_with(b"/*") {
            i = find_bytes(bytes, i + 2, b"*/").map_or(bytes.len(), |end| end + 2);
            continue;
        }
        if syntax
            .line_comments
            .iter()
            .any(|opener| bytes[i..].starts_with(opener.as_bytes()))
        {
            i = find_bytes(bytes, i, b"\n").unwrap_or(bytes.len());
            continue;
        }
        if syntax.triple_quote_blocks
            && (c == b'"' || c == b'\'')
            && bytes[i..].starts_with(&[c, c, c])
        {
            i = find_bytes(bytes, i + 3, &[c, c, c]).map_or(bytes.len(), |end| end + 3);
            continue;
        }
        match c {
            b'"' | b'`' => i = take_string(src, i, c, &mut out),
            b'\'' if syntax.single_quote_strings => i = take_string(src, i, c, &mut out),
            b'\'' => {
                // A character literal (`'x'`, `'\n'`) or a lifetime (`'a`): never a URL, so skip it
                // without letting a stray quote open a string.
                // An escaped one closes at most 11 bytes on: Rust's `'\u{10FFFF}'` and C's
                // `'\U0001F600'` are the longest. The search starts past the escaped character, so
                // `'\''` closes on its real closing quote, not on the quote it escapes.
                i = if bytes.get(i + 1) == Some(&b'\\') {
                    find_bytes(bytes, i + 3, b"'")
                        .filter(|end| *end <= i + 11)
                        .map_or(i + 1, |end| end + 1)
                } else if bytes.get(i + 2) == Some(&b'\'') {
                    i + 3
                } else {
                    i + 1
                };
            }
            _ => i += 1,
        }
    }
    out
}

/// Read one string starting at the opening quote `at`; push its content and return the index
/// after it.
fn take_string(src: &str, at: usize, quote: u8, out: &mut Vec<String>) -> usize {
    let bytes = src.as_bytes();
    let mut j = at + 1;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j += 2,
            b if b == quote => break,
            b'\n' if quote != b'`' => break,
            _ => j += 1,
        }
    }
    let end = j.min(bytes.len());
    out.push(String::from_utf8_lossy(&bytes[at + 1..end]).into_owned());
    (end + 1).min(bytes.len())
}

/// How a [`PROVIDER_HOSTS`] needle must sit in a string to count.
#[derive(Clone, Copy)]
pub(crate) enum HostMatch {
    /// The whole host (a path after it is fine): `api.openai.com`.
    Exact,
    /// One or more labels, then this suffix: `my-resource` + `.openai.azure.com`.
    Suffix,
    /// This prefix, a region, then the second needle: `bedrock-runtime.` `.amazonaws.com`.
    Between(&'static str),
    /// A host and a path, one path segment the code fills in, then this end of a segment:
    /// `api.cloudflare.com/client/v4/accounts/` + an account + `/ai`. Only the host is shown.
    Path(&'static str),
}

/// One row of the reviewed provider host table.
#[derive(Clone, Copy)]
pub(crate) struct HostRow {
    /// The host, or the part of it [`HostRow::matches`] says how to read.
    pub(crate) needle: &'static str,
    pub(crate) matches: HostMatch,
    /// The provider that runs the host, in lowercase, as the AI call map names it (#723); the
    /// four SDK providers' names are the SDK table's. `None` for the customer's own cloud
    /// deployment (Azure OpenAI, Google Vertex AI, Amazon Bedrock), which serves models of more
    /// than one provider, so the host alone does not settle it.
    pub(crate) provider: Option<&'static str>,
    /// The provider's own API documentation the row was checked against. The table tests read
    /// it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) source: &'static str,
}

const fn row(
    needle: &'static str,
    matches: HostMatch,
    provider: Option<&'static str>,
    source: &'static str,
) -> HostRow {
    HostRow {
        needle,
        matches,
        provider,
        source,
    }
}

/// Model provider API hosts: the reviewed table. Each row names the provider's own API
/// documentation as its source. A host here means a string literal naming it is a call site for
/// a model API. A call to a host that is not in this table is seen by the end of its address
/// ([`looks_like_model_call`]) and never passed over without a word.
pub(crate) const PROVIDER_HOSTS: &[HostRow] = &[
    row(
        "api.openai.com",
        HostMatch::Exact,
        Some("openai"),
        "https://platform.openai.com/docs/api-reference",
    ),
    row(
        "api.anthropic.com",
        HostMatch::Exact,
        Some("anthropic"),
        "https://docs.anthropic.com/en/api/getting-started",
    ),
    row(
        "generativelanguage.googleapis.com",
        HostMatch::Exact,
        Some("google"),
        "https://ai.google.dev/api",
    ),
    row(
        "api.mistral.ai",
        HostMatch::Exact,
        Some("mistral"),
        "https://docs.mistral.ai/api/",
    ),
    row(
        "api.cohere.com",
        HostMatch::Exact,
        Some("cohere"),
        "https://docs.cohere.com/reference/about",
    ),
    row(
        "api.cohere.ai",
        HostMatch::Exact,
        Some("cohere"),
        "https://docs.cohere.com/reference/about",
    ),
    row(
        "api.groq.com",
        HostMatch::Exact,
        Some("groq"),
        "https://console.groq.com/docs/api-reference",
    ),
    row(
        "api.together.xyz",
        HostMatch::Exact,
        Some("together"),
        "https://docs.together.ai/reference",
    ),
    row(
        "api.together.ai",
        HostMatch::Exact,
        Some("together"),
        "https://docs.together.ai/reference",
    ),
    row(
        "api.perplexity.ai",
        HostMatch::Exact,
        Some("perplexity"),
        "https://docs.perplexity.ai",
    ),
    row(
        "api.deepseek.com",
        HostMatch::Exact,
        Some("deepseek"),
        "https://api-docs.deepseek.com",
    ),
    row(
        "api.x.ai",
        HostMatch::Exact,
        Some("xai"),
        "https://docs.x.ai",
    ),
    row(
        "api.fireworks.ai",
        HostMatch::Exact,
        Some("fireworks"),
        "https://docs.fireworks.ai/api-reference",
    ),
    row(
        "api.cerebras.ai",
        HostMatch::Exact,
        Some("cerebras"),
        "https://inference-docs.cerebras.ai",
    ),
    row(
        "api.deepinfra.com",
        HostMatch::Exact,
        Some("deepinfra"),
        "https://deepinfra.com/docs",
    ),
    row(
        "api.ai21.com",
        HostMatch::Exact,
        Some("ai21"),
        "https://docs.ai21.com",
    ),
    row(
        "api.voyageai.com",
        HostMatch::Exact,
        Some("voyage"),
        "https://docs.voyageai.com",
    ),
    row(
        "api.jina.ai",
        HostMatch::Exact,
        Some("jina"),
        "https://jina.ai/embeddings",
    ),
    row(
        "api.replicate.com",
        HostMatch::Exact,
        Some("replicate"),
        "https://replicate.com/docs/reference/http",
    ),
    row(
        "openrouter.ai/api",
        HostMatch::Exact,
        Some("openrouter"),
        "https://openrouter.ai/docs/api-reference/overview",
    ),
    row(
        "api-inference.huggingface.co",
        HostMatch::Exact,
        Some("huggingface"),
        "https://huggingface.co/docs/api-inference",
    ),
    row(
        "router.huggingface.co",
        HostMatch::Exact,
        Some("huggingface"),
        "https://huggingface.co/docs/inference-providers",
    ),
    row(
        ".openai.azure.com",
        HostMatch::Suffix,
        None,
        "https://learn.microsoft.com/azure/ai-services/openai/reference",
    ),
    // Vertex AI: regional hosts join the region with a hyphen (`us-central1-aiplatform...`); the
    // global endpoint has none.
    row(
        "-aiplatform.googleapis.com",
        HostMatch::Suffix,
        None,
        "https://cloud.google.com/vertex-ai/docs/reference/rest",
    ),
    row(
        "aiplatform.googleapis.com",
        HostMatch::Exact,
        None,
        "https://cloud.google.com/vertex-ai/docs/reference/rest",
    ),
    row(
        "bedrock-runtime.",
        HostMatch::Between(".amazonaws.com"),
        None,
        "https://docs.aws.amazon.com/bedrock/latest/APIReference/welcome.html",
    ),
    // ── Model gateways (PO, 2026-12-22 on #723) ─────────────────────────────────────────────
    // The gateway is the provider of the call; the model behind it is in the model's name.
    // Lovable's own page names the key it makes for each project (`LOVABLE_API_KEY`,
    // [`GATEWAY_KEYS`]) and not the address. The address is on the page of TanStack AI's Lovable
    // adapter, https://tanstack.com/ai/latest/docs/adapters/lovable (opened 2026-12-22).
    row(
        "ai.gateway.lovable.dev",
        HostMatch::Exact,
        Some("lovable"),
        "https://docs.lovable.dev/features/ai",
    ),
    row(
        "ai-gateway.vercel.sh",
        HostMatch::Exact,
        Some("vercel"),
        "https://vercel.com/docs/ai-gateway/sdks-and-apis/openai-chat-completions",
    ),
    row(
        "gateway.ai.cloudflare.com",
        HostMatch::Exact,
        Some("cloudflare"),
        "https://developers.cloudflare.com/ai-gateway/usage/providers/openai/",
    ),
    row(
        "api.cloudflare.com/client/v4/accounts/",
        HostMatch::Path("/ai"),
        Some("cloudflare"),
        "https://developers.cloudflare.com/ai-gateway/usage/rest-api/",
    ),
    row(
        "eu.openrouter.ai/api",
        HostMatch::Exact,
        Some("openrouter"),
        "https://openrouter.ai/docs/quickstart",
    ),
    row(
        "api.portkey.ai",
        HostMatch::Exact,
        Some("portkey"),
        "https://portkey.ai/docs/api-reference/inference-api/introduction",
    ),
    row(
        "ai-gateway.helicone.ai",
        HostMatch::Exact,
        Some("helicone"),
        "https://docs.helicone.ai/gateway/overview",
    ),
    row(
        "gateway.helicone.ai",
        HostMatch::Exact,
        Some("helicone"),
        "https://docs.helicone.ai/getting-started/integration-method/gateway",
    ),
    row(
        "oai.helicone.ai",
        HostMatch::Exact,
        Some("helicone"),
        "https://docs.helicone.ai/getting-started/integration-method/openai-proxy",
    ),
    row(
        "anthropic.helicone.ai",
        HostMatch::Exact,
        Some("helicone"),
        "https://docs.helicone.ai/integrations/anthropic/javascript",
    ),
];

fn is_host_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-'
}

/// Whether the host text ends cleanly at `end`: no further host label or word character follows.
fn host_ends_at(text: &[u8], end: usize) -> bool {
    match text.get(end) {
        None => true,
        Some(b'.') => !text.get(end + 1).is_some_and(|b| b.is_ascii_alphanumeric()),
        Some(b) => !is_host_char(*b),
    }
}

/// The provider host the lowercased string `s` holds as a whole host, as written there
/// (`api.openai.com`, `my-resource.openai.azure.com`,
/// `bedrock-runtime.us-east-1.amazonaws.com`), or `None`.
fn provider_host(s: &str) -> Option<String> {
    provider_host_row(s).map(|(host, _)| host)
}

/// The provider host the lowercased string `s` holds as a whole host, as written there, with the
/// table row it matched. A [`RUNTIME_PART`] counts as a host label where a cloud deployment row
/// (a suffix or a region gap) expects one, and the host shows it as `*`; for a provider's own
/// host it is a boundary, like any other character that is not part of a host.
fn provider_host_row(s: &str) -> Option<(String, &'static HostRow)> {
    let bytes = s.as_bytes();
    let is_label_char = |b: u8| is_host_char(b) || b == RUNTIME_PART as u8;
    PROVIDER_HOSTS.iter().find_map(|row| {
        let (needle, kind) = (row.needle, &row.matches);
        s.match_indices(needle).find_map(|(at, _)| {
            let before = at.checked_sub(1).map(|i| bytes[i]);
            let after = at + needle.len();
            let span = match kind {
                HostMatch::Exact => (!before.is_some_and(|b| is_host_char(b) || b == b'.')
                    && host_ends_at(bytes, after))
                .then_some((at, after)),
                HostMatch::Suffix => {
                    // The labels before the suffix are part of the host the code calls.
                    let start = bytes[..at]
                        .iter()
                        .rposition(|b| !(is_label_char(*b) || *b == b'.'))
                        .map_or(0, |i| i + 1);
                    (before.is_some_and(is_label_char) && host_ends_at(bytes, after))
                        .then_some((start, after))
                }
                HostMatch::Between(tail) | HostMatch::Path(tail) => {
                    if before.is_some_and(|b| is_host_char(b) || b == b'.') {
                        None
                    } else {
                        s[after..]
                            .find(tail)
                            .filter(|gap| s[after..after + gap].bytes().all(is_label_char))
                            .map(|gap| after + gap + tail.len())
                            .filter(|end| host_ends_at(bytes, *end))
                            .map(|end| (at, end))
                    }
                }
            };
            span.map(|(start, end)| {
                let host = match kind {
                    HostMatch::Path(_) => needle.split('/').next().unwrap_or(needle),
                    _ => &s[start..end],
                };
                (shown_host(host), row)
            })
        })
    })
}

/// A matched host as the map and detection show it: each run of [`RUNTIME_PART`]s is one `*`.
fn shown_host(host: &str) -> String {
    let mut out = String::with_capacity(host.len());
    for c in host.chars() {
        if c != RUNTIME_PART {
            out.push(c);
        } else if !out.ends_with('*') {
            out.push('*');
        }
    }
    out
}

/// The model provider host a string literal's text names as a whole host, lowercased as written
/// there (`api.openai.com`, `my-resource.openai.azure.com`), or `None`. This is how other crates
/// read the one reviewed table ([`PROVIDER_HOSTS`]), so a rule that asks "does this literal call a
/// model API" (the browser rule, #371) answers from the same list detection arms on.
pub fn provider_host_in(literal: &str) -> Option<String> {
    provider_host(&literal.to_ascii_lowercase())
}

/// The character a caller writes for a part of a URL the code fills in when it runs: a template
/// substitution, an f-string field, a `.format` field or the other side of a `+` (#723). A
/// control character, so source text never holds it.
pub const RUNTIME_PART: char = '\u{1}';

/// A model provider host a string literal names, with the provider that runs it (#723).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderHost {
    /// The host as written in the literal, lowercased (`api.openai.com`,
    /// `my-resource.openai.azure.com`).
    pub host: String,
    /// The provider that runs the host, in lowercase (`openai`), or `None` for the customer's own
    /// cloud deployment, which serves models of more than one provider.
    pub provider: Option<&'static str>,
}

/// The model provider host a string literal's text names as a whole host, with its provider, or
/// `None`. The AI call map (#723) reads a plain HTTP call's provider here, from the same reviewed
/// table detection arms on, with each part of the URL the code fills in when it runs written as a
/// [`RUNTIME_PART`] (a cloud deployment host is shown with `*` there: `*.openai.azure.com`).
pub fn provider_host_of(literal: &str) -> Option<ProviderHost> {
    provider_host_row(&literal.to_ascii_lowercase()).map(|(host, row)| ProviderHost {
        host,
        provider: row.provider,
    })
}

/// The environment variables an app builder makes for its model gateway: reading one is a sign
/// that the app uses a model, also where the address is not in the code. Lovable's own page says
/// that it "automatically generates and manages a `LOVABLE_API_KEY` for each project"
/// (https://docs.lovable.dev/features/ai, opened 2026-12-22).
pub const GATEWAY_KEYS: &[&str] = &["LOVABLE_API_KEY"];

/// The ends of the addresses of the model APIs that other services copy: OpenAI's chat and
/// responses and Anthropic's messages.
const MODEL_PATHS: &[&str] = &["/chat/completions", "/v1/responses", "/v1/messages"];

/// Whether a request to `url` looks like a model call through a service the table does not know:
/// a full address, or one that starts with a part the code fills in, whose path ends like a model
/// API's. A path with no host is the app's own server, whose own call counts.
pub fn looks_like_model_call(url: &str) -> bool {
    let lc = url.to_ascii_lowercase();
    let path = lc.split(['?', '#']).next().unwrap_or_default();
    let has_host = path.starts_with("https://")
        || path.starts_with("http://")
        || path.starts_with(RUNTIME_PART);
    has_host
        && MODEL_PATHS
            .iter()
            .any(|end| path.trim_end_matches('/').ends_with(end))
        && provider_host(&lc).is_none()
}

/// Whether the lowercased text `lc` may hold an address [`looks_like_model_call`] sees, or a key
/// of [`GATEWAY_KEYS`]: a quick filter before a file is lexed or parsed.
pub fn may_use_unknown_service(lc: &str) -> bool {
    lc.contains("/chat/completions")
        || lc.contains("/v1/responses")
        || lc.contains("/v1/messages")
        || GATEWAY_KEYS
            .iter()
            .any(|key| lc.contains(&key.to_ascii_lowercase()))
}

/// The gateway key the code reads as a member (`process.env.LOVABLE_API_KEY`), outside comment
/// lines.
fn key_member(content: &str) -> Option<&'static str> {
    GATEWAY_KEYS.iter().copied().find(|key| {
        content
            .lines()
            .map(str::trim_start)
            .filter(|line| !["//", "/*", "*", "#"].iter().any(|c| line.starts_with(c)))
            .any(|line| {
                line.match_indices(key).any(|(at, _)| {
                    let next = line.as_bytes().get(at + key.len());
                    line[..at].ends_with('.')
                        && !next.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                })
            })
    })
}

/// Whether the code, outside comment lines, holds what a request to a model API sends: `model` as
/// a key or a keyword argument, with `messages`, `max_tokens` or `input` beside it in the same
/// object or call.
fn names_a_model_request(content: &str) -> bool {
    /// The most text read around one `model` key.
    const REACH: usize = 4_000;
    let code: String = content
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            !["//", "/*", "*", "#"].iter().any(|c| line.starts_with(c))
        })
        .collect::<Vec<_>>()
        .join("\n");
    let bytes = code.as_bytes();
    let word = |b: Option<&u8>| b.is_some_and(|b| b.is_ascii_alphanumeric() || b"_.$-".contains(b));
    // Where `key` stands as a key: `key:`, `"key":` or `key=`. The conversation may also stand
    // alone (`{ model, messages }`).
    let key_in = |part: &str, key: &str, alone: bool| -> Option<usize> {
        let p = part.as_bytes();
        part.match_indices(key).map(|(at, _)| at).find(|&at| {
            if at > 0 && word(p.get(at - 1)) {
                return false;
            }
            let mut after = at + key.len();
            if matches!(p.get(after), Some(b'"' | b'\'')) {
                after += 1;
            }
            match p.get(after) {
                Some(b':') => true,
                Some(b'=') => !matches!(p.get(after + 1), Some(b'=' | b'>' | b'{')),
                Some(b',' | b' ' | b'}' | b'\n') | None => alone,
                _ => false,
            }
        })
    };
    let mut from = 0;
    while let Some(at) = key_in(&code[from..], "model", false).map(|at| from + at) {
        // The object or the call the key is in: back to the bracket that opens it, then to the one
        // that closes it.
        let mut depth = 0i32;
        let open = (at.saturating_sub(REACH)..at).rev().find(|&i| {
            match bytes[i] {
                b'}' | b')' | b']' => depth += 1,
                b'{' | b'(' | b'[' => depth -= 1,
                _ => {}
            }
            depth < 0
        });
        if let Some(open) = open {
            let mut depth = 0i32;
            let close = (open..bytes.len().min(open + 2 * REACH)).find(|&i| {
                match bytes[i] {
                    b'{' | b'(' | b'[' => depth += 1,
                    b'}' | b')' | b']' => depth -= 1,
                    _ => {}
                }
                depth == 0
            });
            // Both ends are brackets, so the part starts and ends at whole characters.
            let part = close.map_or("", |close| &code[open + 1..close]);
            if key_in(part, "messages", true).is_some()
                || key_in(part, "max_tokens", false).is_some()
                || key_in(part, "input", false).is_some()
            {
                return true;
            }
        }
        from = at + "model".len();
    }
    false
}

/// The host of a full address, as written, without its port's meaning: `llm.acme.dev`.
fn host_shown(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// Whether the lowercased text `lc` holds any row of the reviewed provider table: a quick filter
/// before a file is lexed or parsed. A `false` means no literal in it can name a provider host.
pub fn may_name_provider_host(lc: &str) -> bool {
    PROVIDER_HOSTS.iter().any(|row| lc.contains(row.needle))
}

/// Words that must appear in a source file before it is worth lexing: a provider host or a Deno
/// specifier scheme or CDN. Keeps the scan off the vast majority of files.
fn worth_lexing(lc: &str) -> bool {
    const SPECIFIER_HINTS: &[&str] = &[
        "npm:",
        "jsr:",
        "esm.sh",
        "skypack.dev",
        "unpkg.com",
        "jsdelivr.net",
        "jspm.io",
        "deno.land/x",
    ];
    SPECIFIER_HINTS.iter().any(|h| lc.contains(h))
        || may_name_provider_host(lc)
        || may_use_unknown_service(lc)
}

/// A source file arms when a string literal (never a comment) is an AI specifier or holds a
/// provider host. One signal per distinct specifier or host.
fn source_file(content: &str, lc: &str, syntax: Syntax) -> Vec<Found> {
    if !worth_lexing(lc) {
        return Vec::new();
    }
    let mut out: Vec<Found> = Vec::new();
    for literal in string_literals(content, syntax) {
        if let Some(import) = ai_import(&literal) {
            out.push((import.shown, AiSignalKind::DenoImport));
        }
        if let Some(host) = provider_host(&literal.to_ascii_lowercase()) {
            out.push((host, AiSignalKind::ProviderHost));
        } else if looks_like_model_call(&literal) {
            // `/v1/messages` and `/v1/responses` are also how other services spell an address, so
            // the file must also hold what such a request sends.
            let clear = literal.contains("/chat/completions") || names_a_model_request(content);
            // Only a plain host is shown: an address can hold a user name or a key.
            let host = host_shown(&literal).to_ascii_lowercase();
            let plain = host
                .bytes()
                .all(|b| is_host_char(b) || matches!(b, b'.' | b':'));
            if clear && plain {
                out.push((host, AiSignalKind::ModelService));
            }
        }
        if let Some(key) = GATEWAY_KEYS.iter().find(|k| **k == literal) {
            out.push(((*key).to_string(), AiSignalKind::ModelService));
        }
    }
    if let Some(key) = key_member(content) {
        out.push((key.to_string(), AiSignalKind::ModelService));
    }
    out
}
