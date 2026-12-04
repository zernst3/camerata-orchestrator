//! Deterministic AI detection for stack detection (#370, #723): does this file show that the repo
//! builds on a model API?
//!
//! Three kinds of evidence arm the `AI app` framework label (and so the `ai-app` domain):
//!
//! 1. **A dependency file names an AI library** (#370): model SDKs, agent frameworks, vector
//!    stores, Hugging Face libraries and the MCP SDKs, in `package.json`, the three Python
//!    shapes, `go.mod`, `Cargo.toml`, JVM build files, .NET project files and `Gemfile`. Names are
//!    matched exactly (or by a stated prefix) after the file is parsed, never as substrings, so
//!    `openai-notes`, a keyword, a comment and a `[source] name` do not arm it.
//! 2. **A Deno import names a model SDK** (#723): an `npm:`, `jsr:` or CDN URL specifier in
//!    source, or in `deno.json` and import maps, where there is no `package.json` entry.
//! 3. **Code calls a known model provider host** (#723): a string literal in source holds the host
//!    of an API in [`PROVIDER_HOSTS`]. Comments and documentation never count.
//!
//! Nothing here reads a model, the network or the clock: the same file always gives the same
//! answer. A model reached through a proxy host this module cannot recognize is NOT detected;
//! that gap belongs in the AI coverage statement.

/// Whether `file` (its basename, from `path`) shows AI use. `lc` is `content` lowercased, which
/// the caller already computed for the other detectors.
pub(super) fn arms_ai_app(path: &str, file: &str, content: &str, lc: &str) -> bool {
    match file {
        "package.json" => package_json(content),
        "Pipfile" => pipfile(content),
        "pyproject.toml" => pyproject(content),
        "go.mod" => go_mod(content),
        "Cargo.toml" => cargo_toml(content),
        "pom.xml" => pom_xml(lc),
        "build.gradle" | "build.gradle.kts" | "build.sbt" => gradle(content),
        "Gemfile" => gemfile(content),
        "Directory.Packages.props" => dotnet_project(lc),
        "deno.json" | "deno.jsonc" | "import_map.json" | "import-map.json" => deno_config(content),
        _ if file.starts_with("requirements") && file.ends_with(".txt") => requirements(content),
        _ if file.ends_with(".csproj")
            || file.ends_with(".fsproj")
            || file.ends_with(".vbproj") =>
        {
            dotnet_project(lc)
        }
        _ => match source_syntax(path) {
            Some(syntax) => source_file(content, lc, syntax),
            None => false,
        },
    }
}

// ── The reviewed lists ──────────────────────────────────────────────────────────────────────

/// npm package names (exact). The same list serves `npm:`/`jsr:`/CDN specifiers in Deno code.
const NPM_EXACT: &[&str] = &[
    // Model SDKs.
    "openai",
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
const NPM_SCOPES: &[&str] = &["@langchain/", "@huggingface/"];

/// Python distribution names, normalized (lowercase, `-` for `_` and `.`), exact.
const PYTHON_EXACT: &[&str] = &[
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
const PYTHON_PREFIXES: &[&str] = &["langchain-", "llama-index-", "autogen-"];

/// Go module paths. A require line arms when its path equals one of these or sits below it.
const GO_MODULES: &[&str] = &[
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
const CRATES: &[&str] = &[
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
const JVM_COORDINATES: &[(&str, &str)] = &[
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
const NUGET_PACKAGES: &[&str] = &[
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
const GEMS: &[&str] = &[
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
    NPM_EXACT.contains(&name) || NPM_SCOPES.iter().any(|scope| name.starts_with(scope))
}

/// `package.json`: a key of `dependencies`, `devDependencies`, `peerDependencies` or
/// `optionalDependencies`, or an `npm:` alias value there. Parsed as JSON, so a package name,
/// keyword, script or description never counts.
fn package_json(content: &str) -> bool {
    let Ok(root) =
        serde_json::from_str::<serde_json::Value>(content.trim_start_matches('\u{feff}'))
    else {
        return false;
    };
    [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ]
    .iter()
    .filter_map(|section| root.get(*section)?.as_object())
    .any(|deps| {
        deps.iter().any(|(name, spec)| {
            npm_name_is_ai(name) || spec.as_str().is_some_and(specifier_names_ai_library)
        })
    })
}

/// The distribution name at the start of a requirement string (`openai[extra]>=1; marker`),
/// normalized per PEP 503. `None` for an option line, a URL requirement or an empty line.
fn python_requirement_name(requirement: &str) -> Option<String> {
    let requirement = requirement.trim();
    let end = requirement
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
        .unwrap_or(requirement.len());
    let name = &requirement[..end];
    if name.is_empty() || name.starts_with('-') {
        return None;
    }
    // `name @ https://...` is a direct reference with a real name; a bare URL has no name here.
    Some(name.to_ascii_lowercase().replace(['_', '.'], "-"))
}

fn python_name_is_ai(normalized: &str) -> bool {
    PYTHON_EXACT.contains(&normalized) || PYTHON_PREFIXES.iter().any(|p| normalized.starts_with(p))
}

fn python_requirement_is_ai(requirement: &str) -> bool {
    python_requirement_name(requirement).is_some_and(|n| python_name_is_ai(&n))
}

/// `requirements*.txt`: one requirement per line; `#` starts a comment, option lines start `-`.
fn requirements(content: &str) -> bool {
    content.lines().any(|line| {
        // Everything from the first `#` on is a comment.
        let end = line.bytes().position(|b| b == b'#').unwrap_or(line.len());
        python_requirement_is_ai(&line[..end])
    })
}

/// `Pipfile`: a key under `[packages]` or `[dev-packages]`.
fn pipfile(content: &str) -> bool {
    let mut in_packages = false;
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_packages = matches!(line, "[packages]" | "[dev-packages]");
            continue;
        }
        if in_packages {
            if let Some((key, _)) = line.split_once('=') {
                if python_requirement_is_ai(key.trim().trim_matches('"')) {
                    return true;
                }
            }
        }
    }
    false
}

/// `pyproject.toml`: `[project] dependencies`, `[project.optional-dependencies]`,
/// `[dependency-groups]`, `[tool.uv] dev-dependencies` and the Poetry tables (main, legacy dev
/// and `group.*`).
fn pyproject(content: &str) -> bool {
    let Ok(root) = content.parse::<toml::Table>() else {
        return false;
    };
    let requirement_array = |value: Option<&toml::Value>| {
        value.and_then(toml::Value::as_array).is_some_and(|items| {
            items
                .iter()
                .filter_map(toml::Value::as_str)
                .any(python_requirement_is_ai)
        })
    };
    let table_of_arrays = |value: Option<&toml::Value>| {
        value
            .and_then(toml::Value::as_table)
            .is_some_and(|table| table.values().any(|group| requirement_array(Some(group))))
    };
    let key_in_table = |value: Option<&toml::Value>| {
        value
            .and_then(toml::Value::as_table)
            .is_some_and(|table| table.keys().any(|k| python_requirement_is_ai(k)))
    };
    let project = root.get("project");
    let poetry = root.get("tool").and_then(|t| t.get("poetry"));
    requirement_array(project.and_then(|p| p.get("dependencies")))
        || table_of_arrays(project.and_then(|p| p.get("optional-dependencies")))
        || table_of_arrays(root.get("dependency-groups"))
        || requirement_array(
            root.get("tool")
                .and_then(|t| t.get("uv"))
                .and_then(|u| u.get("dev-dependencies")),
        )
        || key_in_table(poetry.and_then(|p| p.get("dependencies")))
        || key_in_table(poetry.and_then(|p| p.get("dev-dependencies")))
        || poetry
            .and_then(|p| p.get("group"))
            .and_then(toml::Value::as_table)
            .is_some_and(|groups| groups.values().any(|g| key_in_table(g.get("dependencies"))))
}

/// `go.mod`: a direct `require` (single line or block). Comments and `// indirect` lines
/// (transitive, not a choice this repo made) do not count.
fn go_mod(content: &str) -> bool {
    let mut in_block = false;
    for raw in content.lines() {
        let line = raw.trim();
        if in_block {
            if line.starts_with(')') {
                in_block = false;
                continue;
            }
            if go_require_is_ai(line) {
                return true;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("require") {
            let rest = rest.trim();
            if rest.starts_with('(') {
                in_block = true;
            } else if go_require_is_ai(rest) {
                return true;
            }
        }
    }
    false
}

fn go_require_is_ai(entry: &str) -> bool {
    if entry.starts_with("//") || entry.contains("// indirect") {
        return false;
    }
    let path = entry.split_whitespace().next().unwrap_or("");
    GO_MODULES.iter().any(|module| {
        path == *module
            || path
                .strip_prefix(module)
                .is_some_and(|r| r.starts_with('/'))
    })
}

/// `Cargo.toml`: a crate under any `dependencies` table (normal, dev, build, workspace and
/// target-specific), by its key or its `package = "..."` rename.
fn cargo_toml(content: &str) -> bool {
    let Ok(root) = content.parse::<toml::Table>() else {
        return false;
    };
    fn crate_is_ai(name: &str) -> bool {
        let name = name.to_ascii_lowercase().replace('_', "-");
        CRATES.contains(&name.as_str())
    }
    fn table_is_ai(table: &toml::Table) -> bool {
        table.iter().any(|(key, spec)| {
            crate_is_ai(key)
                || spec
                    .get("package")
                    .and_then(toml::Value::as_str)
                    .is_some_and(crate_is_ai)
        })
    }
    fn section_is_ai(parent: &toml::Table) -> bool {
        ["dependencies", "dev-dependencies", "build-dependencies"]
            .iter()
            .filter_map(|k| parent.get(*k)?.as_table())
            .any(table_is_ai)
    }
    section_is_ai(&root)
        || root
            .get("workspace")
            .and_then(toml::Value::as_table)
            .is_some_and(|w| {
                w.get("dependencies")
                    .and_then(toml::Value::as_table)
                    .is_some_and(table_is_ai)
            })
        || root
            .get("target")
            .and_then(toml::Value::as_table)
            .is_some_and(|targets| {
                targets
                    .values()
                    .filter_map(toml::Value::as_table)
                    .any(section_is_ai)
            })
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

/// `pom.xml` (`lc` is the lowercased file): a `<groupId>` (and, where the table names one, an
/// `<artifactId>` prefix) from [`JVM_COORDINATES`], outside comments.
fn pom_xml(lc: &str) -> bool {
    let compact: String = strip_xml_comments(lc)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    JVM_COORDINATES.iter().any(|(group, artifact)| {
        let needle = if artifact.is_empty() {
            format!("<groupid>{group}</groupid>")
        } else {
            format!("<groupid>{group}</groupid><artifactid>{artifact}")
        };
        compact.contains(&needle)
    })
}

/// Gradle (Groovy and Kotlin) and sbt: a quoted `group:artifact` coordinate (sbt: `"group" %`)
/// outside whole-line `//` comments and `/* */` blocks.
fn gradle(content: &str) -> bool {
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
    JVM_COORDINATES.iter().any(|(group, artifact)| {
        ['"', '\''].iter().any(|q| {
            code.contains(&format!("{q}{group}:{artifact}"))
                || (artifact.is_empty() && code.contains(&format!("{q}{group}{q} %")))
        })
    })
}

/// `.csproj`, `.fsproj`, `.vbproj` and `Directory.Packages.props` (`lc` is the lowercased
/// file): a `PackageReference` or `PackageVersion` whose id is in [`NUGET_PACKAGES`].
fn dotnet_project(lc: &str) -> bool {
    let text = strip_xml_comments(lc);
    ["<packagereference", "<packageversion"].iter().any(|tag| {
        text.match_indices(tag).any(|(at, _)| {
            let element = &text[at..];
            let element = &element[..element.find('>').unwrap_or(element.len())];
            ["include=\"", "update=\""].iter().any(|attr| {
                element.find(attr).is_some_and(|i| {
                    let value = &element[i + attr.len()..];
                    let id = &value[..value.find('"').unwrap_or(value.len())];
                    NUGET_PACKAGES
                        .iter()
                        .any(|p| id == *p || id.strip_prefix(p).is_some_and(|r| r.starts_with('.')))
                })
            })
        })
    })
}

/// `Gemfile`: a `gem "name"` line, outside `#` comments.
fn gemfile(content: &str) -> bool {
    content.lines().any(|line| {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("gem") else {
            return false;
        };
        let rest = rest.trim_start();
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            return false;
        };
        let rest = &rest[1..];
        rest.find(quote)
            .is_some_and(|end| GEMS.contains(&&rest[..end]))
    })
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
const NPM_CDNS: &[&str] = &[
    "https://esm.sh/",
    "https://cdn.esm.sh/",
    "https://cdn.skypack.dev/",
    "https://unpkg.com/",
    "https://cdn.jsdelivr.net/npm/",
    "https://ga.jspm.io/npm:",
];

/// Whether an import specifier (`npm:openai@4`, `jsr:@scope/name`, a CDN or `deno.land/x` URL)
/// names a library in the AI list.
fn specifier_names_ai_library(spec: &str) -> bool {
    let spec = spec.trim();
    if let Some(rest) = spec
        .strip_prefix("npm:")
        .or_else(|| spec.strip_prefix("jsr:"))
    {
        return npm_name_is_ai(package_of(rest));
    }
    if let Some(rest) = spec.strip_prefix("https://deno.land/x/") {
        // `ai` is a different project on deno.land; only the unambiguous names count there.
        let name = package_of(rest);
        return name != "ai" && npm_name_is_ai(name);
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
            return npm_name_is_ai(package_of(rest));
        }
    }
    false
}

/// `deno.json`, `deno.jsonc` and import maps: any string value that is an AI specifier. Read
/// with the comment-aware lexer, because Deno allows comments in `deno.jsonc`.
fn deno_config(content: &str) -> bool {
    string_literals(content, JSONC)
        .iter()
        .any(|s| specifier_names_ai_library(s))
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
    if from > bytes.len() {
        return None;
    }
    bytes[from..]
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
                i = if bytes.get(i + 1) == Some(&b'\\') {
                    find_bytes(bytes, i + 2, b"'")
                        .filter(|end| *end < i + 10)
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
enum HostMatch {
    /// The whole host (a path after it is fine): `api.openai.com`.
    Exact,
    /// One or more labels, then this suffix: `my-resource` + `.openai.azure.com`.
    Suffix,
    /// This prefix, a region, then the second needle: `bedrock-runtime.` `.amazonaws.com`.
    Between(&'static str),
}

/// Model provider API hosts: the reviewed table. Each row names the provider's own API
/// documentation as its source. A host here means a string literal naming it is a call site for
/// a model API. A provider reached only through a proxy host is not in this table and is not
/// detected.
const PROVIDER_HOSTS: &[(&str, HostMatch, &str)] = &[
    (
        "api.openai.com",
        HostMatch::Exact,
        "https://platform.openai.com/docs/api-reference",
    ),
    (
        "api.anthropic.com",
        HostMatch::Exact,
        "https://docs.anthropic.com/en/api/getting-started",
    ),
    (
        "generativelanguage.googleapis.com",
        HostMatch::Exact,
        "https://ai.google.dev/api",
    ),
    (
        "api.mistral.ai",
        HostMatch::Exact,
        "https://docs.mistral.ai/api/",
    ),
    (
        "api.cohere.com",
        HostMatch::Exact,
        "https://docs.cohere.com/reference/about",
    ),
    (
        "api.cohere.ai",
        HostMatch::Exact,
        "https://docs.cohere.com/reference/about",
    ),
    (
        "api.groq.com",
        HostMatch::Exact,
        "https://console.groq.com/docs/api-reference",
    ),
    (
        "api.together.xyz",
        HostMatch::Exact,
        "https://docs.together.ai/reference",
    ),
    (
        "api.together.ai",
        HostMatch::Exact,
        "https://docs.together.ai/reference",
    ),
    (
        "api.perplexity.ai",
        HostMatch::Exact,
        "https://docs.perplexity.ai",
    ),
    (
        "api.deepseek.com",
        HostMatch::Exact,
        "https://api-docs.deepseek.com",
    ),
    ("api.x.ai", HostMatch::Exact, "https://docs.x.ai"),
    (
        "api.fireworks.ai",
        HostMatch::Exact,
        "https://docs.fireworks.ai/api-reference",
    ),
    (
        "api.cerebras.ai",
        HostMatch::Exact,
        "https://inference-docs.cerebras.ai",
    ),
    (
        "api.deepinfra.com",
        HostMatch::Exact,
        "https://deepinfra.com/docs",
    ),
    ("api.ai21.com", HostMatch::Exact, "https://docs.ai21.com"),
    (
        "api.voyageai.com",
        HostMatch::Exact,
        "https://docs.voyageai.com",
    ),
    (
        "api.jina.ai",
        HostMatch::Exact,
        "https://jina.ai/embeddings",
    ),
    (
        "api.replicate.com",
        HostMatch::Exact,
        "https://replicate.com/docs/reference/http",
    ),
    (
        "openrouter.ai/api",
        HostMatch::Exact,
        "https://openrouter.ai/docs/api-reference/overview",
    ),
    (
        "api-inference.huggingface.co",
        HostMatch::Exact,
        "https://huggingface.co/docs/api-inference",
    ),
    (
        "router.huggingface.co",
        HostMatch::Exact,
        "https://huggingface.co/docs/inference-providers",
    ),
    (
        ".openai.azure.com",
        HostMatch::Suffix,
        "https://learn.microsoft.com/azure/ai-services/openai/reference",
    ),
    // Vertex AI: regional hosts join the region with a hyphen (`us-central1-aiplatform...`); the
    // global endpoint has none.
    (
        "-aiplatform.googleapis.com",
        HostMatch::Suffix,
        "https://cloud.google.com/vertex-ai/docs/reference/rest",
    ),
    (
        "aiplatform.googleapis.com",
        HostMatch::Exact,
        "https://cloud.google.com/vertex-ai/docs/reference/rest",
    ),
    (
        "bedrock-runtime.",
        HostMatch::Between(".amazonaws.com"),
        "https://docs.aws.amazon.com/bedrock/latest/APIReference/welcome.html",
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

/// Whether the lowercased string `s` holds a provider host as a whole host.
fn string_names_provider_host(s: &str) -> bool {
    let bytes = s.as_bytes();
    PROVIDER_HOSTS.iter().any(|(needle, kind, _source)| {
        s.match_indices(needle).any(|(at, _)| {
            let before = at.checked_sub(1).map(|i| bytes[i]);
            match kind {
                HostMatch::Exact => {
                    !before.is_some_and(|b| is_host_char(b) || b == b'.')
                        && host_ends_at(bytes, at + needle.len())
                }
                HostMatch::Suffix => {
                    before.is_some_and(is_host_char) && host_ends_at(bytes, at + needle.len())
                }
                HostMatch::Between(tail) => {
                    !before.is_some_and(|b| is_host_char(b) || b == b'.')
                        && s[at + needle.len()..]
                            .find(tail)
                            .filter(|gap| {
                                s[at + needle.len()..at + needle.len() + gap]
                                    .bytes()
                                    .all(is_host_char)
                            })
                            .is_some_and(|gap| {
                                host_ends_at(bytes, at + needle.len() + gap + tail.len())
                            })
                }
            }
        })
    })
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
        || PROVIDER_HOSTS
            .iter()
            .any(|(needle, _, _)| lc.contains(needle))
}

/// A source file arms when a string literal (never a comment) is an AI specifier or holds a
/// provider host.
fn source_file(content: &str, lc: &str, syntax: Syntax) -> bool {
    if !worth_lexing(lc) {
        return false;
    }
    string_literals(content, syntax).iter().any(|literal| {
        specifier_names_ai_library(literal)
            || string_names_provider_host(&literal.to_ascii_lowercase())
    })
}
