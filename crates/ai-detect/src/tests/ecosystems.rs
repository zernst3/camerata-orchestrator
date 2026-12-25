//! Failing-first tests for AI detection, one per ecosystem (#370 dependency files, #723 Deno edge
//! functions and plain HTTP calls to model APIs), with their negative twins. Moved from the server
//! with the detection code; each asks [`crate::ai_signals`] whether a file arms the family.

use super::arms;

// ── #370: dependency files, one positive test per ecosystem ──────────────────────────────────

#[test]
fn a_package_json_naming_an_ai_library_arms_ai_app() {
    for lib in [
        "openai",
        "@anthropic-ai/sdk",
        "ai",
        "@google/generative-ai",
        "@google/genai",
        "@mistralai/mistralai",
        "langchain",
        "@langchain/core",
        "@langchain/openai",
        "llamaindex",
        "@pinecone-database/pinecone",
        "chromadb",
        "pgvector",
        "weaviate-client",
        "weaviate-ts-client",
        "@qdrant/js-client-rest",
        "@huggingface/inference",
        "@xenova/transformers",
        "@modelcontextprotocol/sdk",
    ] {
        let manifest = format!(r#"{{"dependencies":{{"{lib}":"^1.0.0"}}}}"#);
        assert!(
            arms(&[("package.json", &manifest)]),
            "{lib} in dependencies must arm ai-app"
        );
    }
}

#[test]
fn a_requirements_txt_naming_an_ai_library_arms_ai_app() {
    for line in [
        "openai==1.30.0",
        "anthropic>=0.30",
        "google-generativeai",
        "google-genai==0.3",
        "mistralai",
        "langchain==0.2.0",
        "langchain-openai==0.1",
        "llama-index==0.10",
        "llama-index-core",
        "crewai",
        "autogen",
        "pyautogen",
        "autogen-agentchat",
        "pinecone-client",
        "pinecone",
        "pgvector",
        "chromadb",
        "weaviate-client",
        "qdrant-client",
        "transformers[torch]>=4.40",
        "mcp",
        "OpenAI_Extras==1; python_version > '3'\nopenai",
    ] {
        let content = format!("flask==3.0\n{line}\n");
        assert!(
            arms(&[("requirements.txt", &content)]),
            "{line:?} in requirements.txt must arm ai-app"
        );
    }
}

#[test]
fn a_pyproject_project_dependencies_array_arms_ai_app() {
    let content = "[project]\nname = \"svc\"\ndependencies = [\n  \"fastapi>=0.110\",\n  \"openai>=1.0\",\n]\n";
    assert!(arms(&[("pyproject.toml", content)]));
}

#[test]
fn a_pyproject_optional_dependencies_and_dependency_groups_arm_ai_app() {
    let optional =
        "[project]\nname = \"svc\"\n[project.optional-dependencies]\nevals = [\"anthropic\"]\n";
    assert!(arms(&[("pyproject.toml", optional)]));
    let group = "[project]\nname = \"svc\"\n[dependency-groups]\ndev = [\"chromadb>=0.5\"]\n";
    assert!(arms(&[("pyproject.toml", group)]));
}

#[test]
fn a_pyproject_poetry_dependencies_table_arms_ai_app() {
    let content = "[tool.poetry.dependencies]\npython = \"^3.11\"\nlangchain = \"^0.2\"\n";
    assert!(arms(&[("pyproject.toml", content)]));
    let dev = "[tool.poetry.group.dev.dependencies]\nllama-index = \"*\"\n";
    assert!(arms(&[("pyproject.toml", dev)]));
}

#[test]
fn a_pipfile_naming_an_ai_library_arms_ai_app() {
    let content =
        "[[source]]\nname = \"pypi\"\n\n[packages]\nrequests = \"*\"\nopenai = \">=1.0\"\n";
    assert!(arms(&[("Pipfile", content)]));
    let dev = "[dev-packages]\nanthropic = \"*\"\n";
    assert!(arms(&[("Pipfile", dev)]));
}

#[test]
fn a_go_mod_naming_an_ai_library_arms_ai_app() {
    for module in [
        "github.com/openai/openai-go v0.1.0",
        "github.com/sashabaranov/go-openai v1.20.0",
        "github.com/anthropics/anthropic-sdk-go v0.2.0",
        "github.com/tmc/langchaingo v0.1.12",
        "github.com/pinecone-io/go-pinecone v1.0.0",
        "github.com/pgvector/pgvector-go v0.2.0",
        "github.com/modelcontextprotocol/go-sdk v0.2.0",
        "github.com/mark3labs/mcp-go v0.8.0",
    ] {
        let block = format!("module example\n\ngo 1.22\n\nrequire (\n\t{module}\n)\n");
        assert!(arms(&[("go.mod", &block)]), "{module} (block form)");
        let single = format!("module example\n\nrequire {module}\n");
        assert!(arms(&[("go.mod", &single)]), "{module} (single-line form)");
    }
}

#[test]
fn a_cargo_toml_naming_an_ai_library_arms_ai_app() {
    for dep in [
        "async-openai = \"0.23\"",
        "anthropic = \"0.0.8\"",
        "rig-core = \"0.2\"",
        "qdrant-client = \"1\"",
        "rmcp = \"0.1\"",
        "pgvector = \"0.4\"",
        "ollama-rs = \"0.2\"",
    ] {
        let content = format!("[package]\nname = \"svc\"\n\n[dependencies]\n{dep}\n");
        assert!(arms(&[("Cargo.toml", &content)]), "{dep}");
    }
    let table = "[dependencies.async-openai]\nversion = \"0.23\"\n";
    assert!(arms(&[("Cargo.toml", table)]));
    let dev = "[dev-dependencies]\nasync-openai = \"0.23\"\n";
    assert!(arms(&[("Cargo.toml", dev)]));
}

#[test]
fn a_jvm_build_file_naming_an_ai_library_arms_ai_app() {
    let pom = "<project><dependencies><dependency>\n  <groupId>dev.langchain4j</groupId>\n  \
               <artifactId>langchain4j</artifactId>\n</dependency></dependencies></project>";
    assert!(arms(&[("pom.xml", pom)]));
    let openai = "<dependency><groupId>com.openai</groupId><artifactId>openai-java</artifactId></dependency>";
    assert!(arms(&[("pom.xml", openai)]));
    for line in [
        "implementation(\"com.openai:openai-java:1.0.0\")",
        "implementation 'com.anthropic:anthropic-java:1.0.0'",
        "implementation(\"org.springframework.ai:spring-ai-openai-spring-boot-starter:1.0.0\")",
        "implementation(\"dev.langchain4j:langchain4j:0.30.0\")",
    ] {
        let content = format!("dependencies {{\n    {line}\n}}\n");
        assert!(arms(&[("build.gradle", &content)]), "{line}");
        assert!(arms(&[("app/build.gradle.kts", &content)]), "{line} (kts)");
    }
}

#[test]
fn a_dotnet_project_file_naming_an_ai_library_arms_ai_app() {
    for package in [
        "OpenAI",
        "Azure.AI.OpenAI",
        "Anthropic.SDK",
        "Microsoft.SemanticKernel",
        "Microsoft.SemanticKernel.Connectors.OpenAI",
        "ModelContextProtocol",
    ] {
        let content = format!(
            "<Project Sdk=\"Microsoft.NET.Sdk\"><ItemGroup>\
             <PackageReference Include=\"{package}\" Version=\"1.0.0\" />\
             </ItemGroup></Project>"
        );
        assert!(arms(&[("src/App.csproj", &content)]), "{package}");
    }
}

#[test]
fn a_gemfile_naming_an_ai_library_arms_ai_app() {
    for gem in [
        "ruby-openai",
        "anthropic",
        "langchainrb",
        "ruby_llm",
        "pinecone",
        "qdrant-ruby",
    ] {
        let content =
            format!("source 'https://rubygems.org'\ngem 'rails'\ngem \"{gem}\", \"~> 1.0\"\n");
        assert!(arms(&[("Gemfile", &content)]), "{gem}");
    }
}

// ── #723: Deno edge functions and plain HTTP calls to model APIs ─────────────────────────────

#[test]
fn a_supabase_edge_function_with_an_esm_sh_import_arms_ai_app() {
    for url in [
        "https://esm.sh/openai@4.52.0",
        "https://esm.sh/v135/openai@4.52.0",
        "https://esm.sh/@anthropic-ai/sdk@0.30",
        "https://esm.sh/*langchain@0.2.0",
        "https://deno.land/x/openai@v4.24.0/mod.ts",
        "https://cdn.skypack.dev/openai",
    ] {
        let content = format!("import OpenAI from \"{url}\";\n");
        assert!(
            arms(&[("supabase/functions/x/index.ts", &content)]),
            "{url}"
        );
    }
}

#[test]
fn a_jsr_specifier_and_a_deno_import_map_arm_ai_app() {
    assert!(arms(&[(
        "supabase/functions/x/index.ts",
        "import { Client } from \"jsr:@modelcontextprotocol/sdk\";\n"
    )]));
    assert!(arms(&[(
        "supabase/functions/x/deno.json",
        "{\n  // models\n  \"imports\": { \"openai\": \"npm:openai@4\" }\n}\n"
    )]));
    assert!(arms(&[(
        "supabase/functions/import_map.json",
        r#"{"imports":{"ai":"https://esm.sh/ai@3"}}"#
    )]));
}

#[test]
fn a_call_to_each_known_provider_host_arms_ai_app() {
    for url in [
        "https://api.openai.com/v1/responses",
        "https://api.anthropic.com/v1/messages",
        "https://generativelanguage.googleapis.com/v1beta/models",
        "https://api.mistral.ai/v1/chat/completions",
        "https://api.cohere.com/v2/chat",
        "https://api.groq.com/openai/v1/chat/completions",
        "https://openrouter.ai/api/v1/chat/completions",
        "https://my-resource.openai.azure.com/openai/deployments/x/chat/completions",
        "https://us-central1-aiplatform.googleapis.com/v1/projects/p",
        "https://aiplatform.googleapis.com/v1/projects/p",
        "https://bedrock-runtime.us-east-1.amazonaws.com/model/x/invoke",
    ] {
        let ts = format!("const r = await fetch(`{url}`);\n");
        assert!(arms(&[("src/ai.ts", &ts)]), "{url} (ts)");
        let py = format!("r = requests.post('{url}', json=body)\n");
        assert!(arms(&[("app/ai.py", &py)]), "{url} (py)");
        let go = format!("resp, err := http.Post(\"{url}\", \"application/json\", body)\n");
        assert!(arms(&[("main.go", &go)]), "{url} (go)");
        let rs = format!("let r = client.post(\"{url}\").send().await?;\n");
        assert!(arms(&[("src/main.rs", &rs)]), "{url} (rs)");
    }
}

// ── Agent libraries, each as the only sign of AI in the app ──────────────────────────────────

#[test]
fn an_app_with_only_an_npm_agent_library_arms_ai_app() {
    for lib in [
        "@openai/agents",
        "@anthropic-ai/claude-agent-sdk",
        "@google/adk",
        "@mastra/core",
        "@strands-agents/sdk",
        "@openai/agents-core",
        "@openai/agents-realtime",
        "@livekit/agents",
        "@earendil-works/pi-agent-core",
        "agents",
        "deepagents",
        "genkit",
        "@openai/codex-sdk",
        "@github/copilot-sdk",
        "@cursor/sdk",
        "@modelcontextprotocol/server",
        "@modelcontextprotocol/client",
        // The AI SDK's providers and hooks, without the `ai` package beside them.
        "@ai-sdk/openai",
        "@ai-sdk/react",
    ] {
        let manifest = format!(r#"{{"dependencies":{{"express":"5","{lib}":"^1.0.0"}}}}"#);
        assert!(arms(&[("package.json", &manifest)]), "{lib}");
    }
}

#[test]
fn an_app_with_only_a_python_agent_library_arms_ai_app() {
    for lib in [
        "openai-agents",
        "claude-agent-sdk",
        "google-adk",
        "langgraph",
        "pydantic-ai",
        "pydantic-ai-slim[openai]",
        "smolagents",
        "strands-agents",
        "semantic-kernel",
        "agent-framework",
        "agent-framework-openai",
        "langgraph-sdk",
        "deepagents",
        "dspy",
        "agno",
        "livekit-agents",
        "pipecat-ai",
        "openai-codex",
    ] {
        let content = format!("fastapi==0.110\n{lib}>=0.1\n");
        assert!(arms(&[("requirements.txt", &content)]), "{lib}");
    }
}

#[test]
fn a_name_that_only_looks_like_an_agent_library_does_not_arm() {
    for lib in [
        "@openai/agents-notes",
        "@acme/agents",
        "@acme/claude-agent-sdk",
        "@ai-sdkish/openai",
        "ai-sdk-notes",
        "@mastra-notes/core",
        "user-agents",
        "agents-notes",
    ] {
        let manifest = format!(r#"{{"dependencies":{{"{lib}":"1"}}}}"#);
        assert!(!arms(&[("package.json", &manifest)]), "{lib}");
    }
    for lib in [
        "openai-agents-notes",
        "my-langgraph",
        "pydantic",
        "user-agents",
    ] {
        assert!(
            !arms(&[("requirements.txt", &format!("{lib}==1\n"))]),
            "{lib}"
        );
    }
}

// ── Negative twins ───────────────────────────────────────────────────────────────────────────

#[test]
fn a_package_whose_name_merely_contains_an_ai_library_name_does_not_arm() {
    for manifest in [
        r#"{"dependencies":{"openai-notes":"1.0.0"}}"#,
        r#"{"dependencies":{"my-anthropic-tools":"1.0.0"}}"#,
        r#"{"dependencies":{"mcp-utils":"1.0.0"}}"#,
        r#"{"dependencies":{"openai-like":"1.0.0"}}"#,
        r#"{"dependencies":{"@acme/openai":"1.0.0"}}"#,
        r#"{"dependencies":{"@langchainish/core":"1.0.0"}}"#,
        // Names and keywords are not dependencies.
        r#"{"name":"openai","keywords":["openai","anthropic"],"dependencies":{"express":"4"}}"#,
        // A script called `ai` is not the Vercel `ai` package.
        r#"{"scripts":{"ai":"node ai.js"},"dependencies":{"express":"4"}}"#,
        r#"{"description":"uses \"openai\" internally","dependencies":{"express":"4"}}"#,
    ] {
        assert!(!arms(&[("package.json", manifest)]), "{manifest}");
    }
}

#[test]
fn a_python_name_that_merely_contains_an_ai_library_name_does_not_arm() {
    let content = "# openai\n#anthropic==1\nopenai-like==1.0\nmcp-utils\nmy-openai-tools\n\
                   transformers-stream\nflask==3.0  # not openai\n-r other.txt\n";
    assert!(!arms(&[("requirements.txt", content)]));
    let pyproject = "[project]\nname = \"openai-notes\"\nkeywords = [\"openai\", \"langchain\"]\n\
                     description = \"talks to anthropic\"\ndependencies = [\"fastapi\"]\n";
    assert!(!arms(&[("pyproject.toml", pyproject)]));
    let pipfile =
        "[[source]]\nname = \"openai\"\n\n[packages]\nrequests = \"*\"\n# anthropic = \"*\"\n";
    assert!(!arms(&[("Pipfile", pipfile)]));
}

#[test]
fn other_ecosystems_do_not_arm_on_look_alikes_or_comments() {
    assert!(!arms(&[(
        "go.mod",
        "module example\n\nrequire (\n\t// github.com/openai/openai-go v1\n\tgithub.com/acme/openai-go-notes v1.0.0\n\tgithub.com/gin-gonic/gin v1.9.1\n)\n"
    )]));
    assert!(!arms(&[(
        "Cargo.toml",
        "[package]\nname = \"async-openai-notes\"\nkeywords = [\"openai\"]\n\n[dependencies]\nserde = \"1\"\n"
    )]));
    assert!(!arms(&[(
        "pom.xml",
        "<!-- <groupId>dev.langchain4j</groupId> -->\n<dependency><groupId>org.acme</groupId><artifactId>openai-notes</artifactId></dependency>"
    )]));
    assert!(!arms(&[(
        "build.gradle",
        "dependencies {\n    // implementation 'com.openai:openai-java:1'\n    implementation 'org.acme:openai-notes:1'\n}\n"
    )]));
    assert!(!arms(&[(
        "App.csproj",
        "<Project><!-- <PackageReference Include=\"OpenAI\" /> --><ItemGroup><PackageReference Include=\"OpenAIish\" /></ItemGroup></Project>"
    )]));
    assert!(!arms(&[(
        "Gemfile",
        "gem 'rails'\n# gem 'ruby-openai'\ngem 'openai-notes'\n"
    )]));
}

#[test]
fn a_comment_mentioning_a_provider_host_or_import_does_not_arm() {
    for (path, content) in [
        (
            "src/ai.ts",
            "// TODO call https://api.openai.com/v1 later\nexport const x = 1;\n",
        ),
        (
            "src/ai.ts",
            "/* https://api.anthropic.com/v1/messages\n   import x from \"npm:openai\" */\nexport const x = 1;\n",
        ),
        (
            "app/ai.py",
            "# POST https://api.openai.com/v1/chat/completions\nprint('hi')\n",
        ),
        (
            "main.go",
            "// resp, _ := http.Post(\"https://api.groq.com/v1\", \"\", nil)\npackage main\n",
        ),
        (
            "supabase/functions/x/index.ts",
            "// import OpenAI from \"npm:openai\";\nDeno.serve(() => new Response(\"ok\"));\n",
        ),
        // A host that only contains a provider host as a suffix of another name.
        (
            "src/ai.ts",
            "fetch(\"https://notapi.openai.com.example.org/v1\");\n",
        ),
        // Documentation is not code that calls the API.
        ("docs/api.md", "Call https://api.openai.com/v1 with a key."),
    ] {
        assert!(!arms(&[(path, content)]), "{path}: {content}");
    }
}

#[test]
fn a_deno_import_of_a_look_alike_does_not_arm() {
    assert!(!arms(&[(
        "supabase/functions/x/index.ts",
        "import a from \"npm:openai-notes\";\nimport b from \"https://esm.sh/mcp-utils\";\nimport c from \"jsr:@std/assert\";\nimport d from \"npm:express@4\";\n"
    )]));
    assert!(!arms(&[(
        "supabase/functions/x/deno.json",
        r#"{"name":"openai","imports":{"openai":"https://example.org/openai.ts","@std/assert":"jsr:@std/assert@1"}}"#
    )]));
}
