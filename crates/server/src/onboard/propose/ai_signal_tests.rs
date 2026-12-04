//! Round 2 tests for AI detection (#370, #723): the signal list `detect_stack` returns with the
//! stack (file, library, kind), JSR names, the review's edge cases, and one case through
//! `detect_stack` for every row of the reviewed tables (cargo-mutants never mutates a const
//! table, so a row with no case could be wrong and nothing would notice).

use super::ai_detect::{
    HostMatch, CRATES, GEMS, GO_MODULES, JSR_PACKAGES, JVM_COORDINATES, NPM_CDNS, NPM_EXACT,
    NPM_SCOPES, NUGET_PACKAGES, PROVIDER_HOSTS, PYTHON_EXACT, PYTHON_PREFIXES,
};
use super::{detect_stack, domains_for_stack};
use crate::onboard::{AiSignal, AiSignalKind, RepoStack};

use AiSignalKind::{DenoImport, Dependency, DevDependency, ProviderHost};

fn stack(pairs: &[(&str, &str)]) -> RepoStack {
    let files: Vec<(String, String)> = pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    detect_stack("acme/app", &files)
}

fn signal(file: &str, library: &str, kind: AiSignalKind) -> AiSignal {
    AiSignal {
        file: file.to_string(),
        library: library.to_string(),
        kind,
    }
}

/// The signals of a repo, after checking that they agree with the `AI app` label and the
/// `ai-app` domain: signals exactly when the label is there.
fn signals(pairs: &[(&str, &str)]) -> Vec<AiSignal> {
    let stack = stack(pairs);
    let labelled = stack.frameworks.iter().any(|f| f == "AI app");
    let domain = domains_for_stack(&stack).iter().any(|d| d == "ai-app");
    assert_eq!(labelled, domain, "label and domain disagree: {stack:?}");
    assert_eq!(
        labelled,
        !stack.ai_signals.is_empty(),
        "label and signals disagree: {stack:?}"
    );
    stack.ai_signals
}

// ── The signal list (the PO's criteria, 2026-12-04) ─────────────────────────────────────────

#[test]
fn detect_stack_returns_each_ai_signal_with_its_file_library_and_kind() {
    let got = signals(&[
        (
            "package.json",
            r#"{"dependencies":{"express":"4","openai":"4.52.0"},"devDependencies":{"@anthropic-ai/sdk":"0.30.0"}}"#,
        ),
        (
            "supabase/functions/chat/index.ts",
            "import OpenAI from \"npm:openai@4.52.0\";\n\
             const r = await fetch(\"https://api.openai.com/v1/chat/completions\");\n",
        ),
        (
            "README.md",
            "We call https://api.anthropic.com from the backend.",
        ),
    ]);
    assert_eq!(
        got,
        vec![
            signal("package.json", "openai", Dependency),
            signal("package.json", "@anthropic-ai/sdk", DevDependency),
            signal("supabase/functions/chat/index.ts", "npm:openai", DenoImport),
            signal(
                "supabase/functions/chat/index.ts",
                "api.openai.com",
                ProviderHost
            ),
        ]
    );
}

#[test]
fn a_repo_with_no_ai_signal_has_an_empty_list_and_serializes_as_before() {
    let stack = stack(&[
        (
            "package.json",
            r#"{"dependencies":{"express":"4","openai-notes":"1"}}"#,
        ),
        (
            "src/server.js",
            "// fetch('https://api.openai.com') one day\n",
        ),
    ]);
    assert!(stack.ai_signals.is_empty(), "{stack:?}");
    let json = serde_json::to_value(&stack).unwrap();
    assert!(json.get("ai_signals").is_none(), "{json}");
    // A stack saved before the field existed reads back with no signals.
    let old: RepoStack =
        serde_json::from_str(r#"{"repo":"acme/app","languages":[],"frameworks":["AI app"]}"#)
            .unwrap();
    assert!(old.ai_signals.is_empty());
}

#[test]
fn the_signals_serialize_with_file_library_and_a_snake_case_kind() {
    let stack = stack(&[("package.json", r#"{"devDependencies":{"openai":"4"}}"#)]);
    let json = serde_json::to_value(&stack).unwrap();
    assert_eq!(
        json["ai_signals"],
        serde_json::json!([{"file": "package.json", "library": "openai", "kind": "dev_dependency"}])
    );
}

#[test]
fn signals_are_listed_by_kind_then_file_and_each_appears_once() {
    let got = signals(&[
        (
            "z/ai.ts",
            "fetch(\"https://api.openai.com/v1\");\nfetch(\"https://api.openai.com/v2\");\n",
        ),
        ("b/package.json", r#"{"dependencies":{"openai":"4"}}"#),
        ("a/package.json", r#"{"dependencies":{"openai":"4"}}"#),
        ("a/index.ts", "import x from \"npm:openai\";\n"),
    ]);
    assert_eq!(
        got,
        vec![
            signal("a/package.json", "openai", Dependency),
            signal("b/package.json", "openai", Dependency),
            signal("a/index.ts", "npm:openai", DenoImport),
            signal("z/ai.ts", "api.openai.com", ProviderHost),
        ]
    );
}

#[test]
fn a_provider_host_is_shown_as_the_code_writes_it() {
    for (url, host) in [
        (
            "https://my-resource.openai.azure.com/openai/deployments/x",
            "my-resource.openai.azure.com",
        ),
        (
            "https://bedrock-runtime.us-east-1.amazonaws.com/model/x/invoke",
            "bedrock-runtime.us-east-1.amazonaws.com",
        ),
        (
            "https://us-central1-aiplatform.googleapis.com/v1/projects/p",
            "us-central1-aiplatform.googleapis.com",
        ),
        ("https://API.OpenAI.com/v1", "api.openai.com"),
        ("https://openrouter.ai/api/v1/chat", "openrouter.ai/api"),
    ] {
        let content = format!("const r = await fetch(\"{url}\");\n");
        assert_eq!(
            signals(&[("src/ai.ts", &content)]),
            vec![signal("src/ai.ts", host, ProviderHost)],
            "{url}"
        );
    }
}

#[test]
fn an_import_specifier_is_shown_with_its_scheme_or_cdn_and_no_version() {
    for (spec, shown) in [
        ("npm:@anthropic-ai/sdk@0.30.0", "npm:@anthropic-ai/sdk"),
        ("jsr:@openai/openai@4.70.0", "jsr:@openai/openai"),
        ("https://esm.sh/v135/openai@4.52.0", "esm.sh/openai"),
        (
            "https://deno.land/x/openai@v4.24.0/mod.ts",
            "deno.land/x/openai",
        ),
        (
            "https://cdn.jsdelivr.net/npm/openai@4/+esm",
            "cdn.jsdelivr.net/npm/openai",
        ),
    ] {
        let content = format!("import x from \"{spec}\";\n");
        assert_eq!(
            signals(&[("supabase/functions/x/index.ts", &content)]),
            vec![signal("supabase/functions/x/index.ts", shown, DenoImport)],
            "{spec}"
        );
    }
    // An import map gives the same signal, and a package.json alias names the package.
    assert_eq!(
        signals(&[(
            "supabase/functions/deno.json",
            r#"{"imports":{"openai":"npm:openai@4"}}"#
        )]),
        vec![signal(
            "supabase/functions/deno.json",
            "npm:openai",
            DenoImport
        )]
    );
    assert_eq!(
        signals(&[("package.json", r#"{"dependencies":{"llm":"npm:openai@4"}}"#)]),
        vec![signal("package.json", "openai", Dependency)]
    );
}

#[test]
fn dev_dependencies_are_told_apart_in_every_file_that_has_them() {
    for (path, content, library, kind) in [
        (
            "package.json",
            r#"{"peerDependencies":{"openai":"4"}}"#,
            "openai",
            Dependency,
        ),
        (
            "package.json",
            r#"{"optionalDependencies":{"openai":"4"}}"#,
            "openai",
            Dependency,
        ),
        (
            "Pipfile",
            "[packages]\nopenai = \"*\"\n",
            "openai",
            Dependency,
        ),
        (
            "Pipfile",
            "[dev-packages]\nopenai = \"*\"\n",
            "openai",
            DevDependency,
        ),
        (
            "pyproject.toml",
            "[project]\nname = \"s\"\ndependencies = [\"OpenAI>=1\"]\n",
            "openai",
            Dependency,
        ),
        (
            "pyproject.toml",
            "[project]\nname = \"s\"\n[project.optional-dependencies]\nai = [\"openai\"]\n",
            "openai",
            Dependency,
        ),
        (
            "pyproject.toml",
            "[dependency-groups]\ndev = [\"openai\"]\n",
            "openai",
            DevDependency,
        ),
        (
            "pyproject.toml",
            "[tool.uv]\ndev-dependencies = [\"openai\"]\n",
            "openai",
            DevDependency,
        ),
        (
            "pyproject.toml",
            "[tool.poetry.dependencies]\nopenai = \"^1\"\n",
            "openai",
            Dependency,
        ),
        (
            "pyproject.toml",
            "[tool.poetry.dev-dependencies]\nopenai = \"^1\"\n",
            "openai",
            DevDependency,
        ),
        (
            "pyproject.toml",
            "[tool.poetry.group.test.dependencies]\nopenai = \"^1\"\n",
            "openai",
            DevDependency,
        ),
        (
            "Cargo.toml",
            "[dependencies]\nasync-openai = \"0.23\"\n",
            "async-openai",
            Dependency,
        ),
        (
            "Cargo.toml",
            "[dev-dependencies]\nasync-openai = \"0.23\"\n",
            "async-openai",
            DevDependency,
        ),
        (
            "Cargo.toml",
            "[build-dependencies]\nasync-openai = \"0.23\"\n",
            "async-openai",
            Dependency,
        ),
        (
            "Cargo.toml",
            "[workspace.dependencies]\nasync-openai = \"0.23\"\n",
            "async-openai",
            Dependency,
        ),
        (
            "Cargo.toml",
            "[target.'cfg(unix)'.dev-dependencies]\nasync-openai = \"0.23\"\n",
            "async-openai",
            DevDependency,
        ),
        (
            "Cargo.toml",
            "[dependencies]\nllm = { package = \"async-openai\", version = \"0.23\" }\n",
            "async-openai",
            Dependency,
        ),
    ] {
        assert_eq!(
            signals(&[(path, content)]),
            vec![signal(path, library, kind)],
            "{path}: {content}"
        );
    }
}

#[test]
fn a_nuget_id_is_shown_with_its_own_case() {
    let content = "<Project><!-- note --><ItemGroup>\
                   <PackageReference Include=\"Azure.AI.OpenAI\" Version=\"2\" />\
                   <PackageVersion Update=\"Microsoft.SemanticKernel.Core\" Version=\"1\" />\
                   <PackageReference Include=\"Serilog\" />\
                   </ItemGroup></Project>";
    assert_eq!(
        signals(&[("src/App.csproj", content)]),
        vec![
            signal("src/App.csproj", "Azure.AI.OpenAI", Dependency),
            signal(
                "src/App.csproj",
                "Microsoft.SemanticKernel.Core",
                Dependency
            ),
        ]
    );
}

#[test]
fn the_edge_function_fixture_lists_its_signals_through_the_real_file_reader() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ai_detection/edge_function_fetch_only_repo");
    let extracted =
        crate::onboard::read_local_repo_files(&root, &crate::onboard::scope::RepoScope::none())
            .unwrap();
    let stack = detect_stack("acme/edge", &extracted.files);
    assert_eq!(
        stack.ai_signals,
        vec![signal(
            "supabase/functions/chat/index.ts",
            "api.openai.com",
            ProviderHost
        )],
        "{stack:?}"
    );
}

// ── JSR names (round 1 review, item 3) ──────────────────────────────────────────────────────

#[test]
fn an_official_jsr_package_arms_ai_app() {
    assert_eq!(
        signals(&[(
            "supabase/functions/chat/index.ts",
            "import OpenAI from \"jsr:@openai/openai\";\n"
        )]),
        vec![signal(
            "supabase/functions/chat/index.ts",
            "jsr:@openai/openai",
            DenoImport
        )]
    );
    // A scoped npm-list name on JSR keeps its name.
    assert_eq!(
        signals(&[(
            "supabase/functions/chat/deno.json",
            r#"{"imports":{"@langchain/core":"jsr:@langchain/core@0.3"}}"#
        )]),
        vec![signal(
            "supabase/functions/chat/deno.json",
            "jsr:@langchain/core",
            DenoImport
        )]
    );
}

#[test]
fn a_jsr_look_alike_or_an_unscoped_name_does_not_arm() {
    for spec in [
        "jsr:@acme/openai",
        "jsr:@openai/openai-notes",
        "jsr:openai",
        "jsr:@std/assert",
    ] {
        let content = format!("import x from \"{spec}\";\n");
        assert!(
            signals(&[("supabase/functions/x/index.ts", &content)]).is_empty(),
            "{spec}"
        );
    }
}

#[test]
fn every_jsr_table_row_arms_ai_app() {
    for name in JSR_PACKAGES {
        let content = format!("import x from \"jsr:{name}@1\";\n");
        assert_eq!(
            signals(&[("supabase/functions/x/index.ts", &content)]),
            vec![signal(
                "supabase/functions/x/index.ts",
                &format!("jsr:{name}"),
                DenoImport
            )],
            "{name}"
        );
        // A JSR-only name is not an npm package name.
        let manifest = format!(r#"{{"dependencies":{{"{name}":"1"}}}}"#);
        assert!(signals(&[("package.json", &manifest)]).is_empty(), "{name}");
    }
}

// ── The review's edge cases (round 1 nits) ──────────────────────────────────────────────────

/// Detection does not judge what a file is for: a provider host in a test file and an AI library
/// in a fixture's `package.json` both arm the family (TECHNICAL.md, "AI detection"). #370 does
/// not exempt tests, and a false arm costs a few rules that find nothing.
#[test]
fn a_host_in_a_test_file_and_a_fixture_package_json_arm_ai_app() {
    assert_eq!(
        signals(&[(
            "src/__tests__/chat.test.ts",
            "nock(\"https://api.openai.com\").post(\"/v1/chat/completions\").reply(200, {});\n"
        )]),
        vec![signal(
            "src/__tests__/chat.test.ts",
            "api.openai.com",
            ProviderHost
        )]
    );
    assert_eq!(
        signals(&[(
            "tests/fixtures/sample/package.json",
            r#"{"dependencies":{"openai":"4"}}"#
        )]),
        vec![signal(
            "tests/fixtures/sample/package.json",
            "openai",
            Dependency
        )]
    );
}

#[test]
fn a_lockfile_alone_does_not_arm_ai_app() {
    for (path, content) in [
        (
            "package-lock.json",
            r#"{"name":"app","lockfileVersion":3,"packages":{"node_modules/openai":{"version":"4.52.0"}},"dependencies":{"openai":{"version":"4.52.0"}}}"#,
        ),
        ("yarn.lock", "openai@^4.52.0:\n  version \"4.52.0\"\n"),
        (
            "pnpm-lock.yaml",
            "packages:\n  /openai@4.52.0:\n    resolution: {}\n",
        ),
        (
            "poetry.lock",
            "[[package]]\nname = \"openai\"\nversion = \"1.30.0\"\n",
        ),
        (
            "Cargo.lock",
            "[[package]]\nname = \"async-openai\"\nversion = \"0.23.0\"\n",
        ),
        ("go.sum", "github.com/openai/openai-go v0.1.0 h1:abc=\n"),
        ("Gemfile.lock", "GEM\n  specs:\n    ruby-openai (7.0.0)\n"),
    ] {
        assert!(signals(&[(path, content)]).is_empty(), "{path}");
    }
}

/// A Gradle version catalog is not read (TECHNICAL.md lists it as not detected): only the build
/// file that uses the alias would arm, and an alias (`libs.openai`) is not a coordinate.
#[test]
fn a_gradle_version_catalog_is_not_detected() {
    assert!(signals(&[
        (
            "gradle/libs.versions.toml",
            "[libraries]\nopenai = { module = \"com.openai:openai-java\", version = \"1.0.0\" }\n",
        ),
        (
            "build.gradle.kts",
            "dependencies {\n    implementation(libs.openai)\n}\n",
        ),
    ])
    .is_empty());
}

// ── Every row of every reviewed table, through `detect_stack` ───────────────────────────────

#[test]
fn every_npm_name_and_scope_arms_ai_app() {
    for name in NPM_EXACT {
        let manifest = format!(r#"{{"dependencies":{{"{name}":"1"}}}}"#);
        assert_eq!(
            signals(&[("package.json", &manifest)]),
            vec![signal("package.json", name, Dependency)],
            "{name}"
        );
    }
    for scope in NPM_SCOPES {
        let name = format!("{scope}anything");
        let manifest = format!(r#"{{"dependencies":{{"{name}":"1"}}}}"#);
        assert_eq!(
            signals(&[("package.json", &manifest)]),
            vec![signal("package.json", &name, Dependency)],
            "{scope}"
        );
        // The scope without its slash is another scope.
        let other = format!("{}x/pkg", scope.trim_end_matches('/'));
        let manifest = format!(r#"{{"dependencies":{{"{other}":"1"}}}}"#);
        assert!(
            signals(&[("package.json", &manifest)]).is_empty(),
            "{other}"
        );
    }
}

#[test]
fn every_python_name_and_prefix_arms_ai_app() {
    for name in PYTHON_EXACT {
        assert_eq!(
            signals(&[("requirements.txt", &format!("{name}==1.0\n"))]),
            vec![signal("requirements.txt", name, Dependency)],
            "{name}"
        );
    }
    for prefix in PYTHON_PREFIXES {
        let name = format!("{prefix}extra");
        assert_eq!(
            signals(&[("requirements.txt", &format!("{name}\n"))]),
            vec![signal("requirements.txt", &name, Dependency)],
            "{prefix}"
        );
    }
}

#[test]
fn every_go_module_arms_ai_app_and_a_sub_package_counts() {
    for module in GO_MODULES {
        let go_mod = format!("module example\n\nrequire (\n\t{module} v1.0.0\n)\n");
        assert_eq!(
            signals(&[("go.mod", &go_mod)]),
            vec![signal("go.mod", module, Dependency)],
            "{module}"
        );
        let sub = format!("{module}/v2");
        let go_mod = format!("module example\n\nrequire {sub} v2.0.0\n");
        assert_eq!(
            signals(&[("go.mod", &go_mod)]),
            vec![signal("go.mod", &sub, Dependency)],
            "{sub}"
        );
        let look_alike = format!("module example\n\nrequire {module}-notes v1.0.0\n");
        assert!(signals(&[("go.mod", &look_alike)]).is_empty(), "{module}");
        let indirect = format!("module example\n\nrequire {module} v1.0.0 // indirect\n");
        assert!(signals(&[("go.mod", &indirect)]).is_empty(), "{module}");
    }
}

#[test]
fn every_crate_arms_ai_app() {
    for name in CRATES {
        let content = format!("[package]\nname = \"svc\"\n\n[dependencies]\n{name} = \"1\"\n");
        assert_eq!(
            signals(&[("Cargo.toml", &content)]),
            vec![signal("Cargo.toml", name, Dependency)],
            "{name}"
        );
        // Cargo reads `_` and `-` as the same name.
        let underscored = name.replace('-', "_");
        let content = format!("[dependencies]\n{underscored} = \"1\"\n");
        assert_eq!(
            signals(&[("Cargo.toml", &content)]),
            vec![signal("Cargo.toml", &underscored, Dependency)],
            "{underscored}"
        );
    }
}

#[test]
fn every_jvm_coordinate_arms_ai_app_in_maven_gradle_and_sbt() {
    for (group, artifact) in JVM_COORDINATES {
        let artifact_id = if artifact.is_empty() {
            "client".to_string()
        } else {
            format!("{artifact}-extra")
        };
        let shown = if artifact.is_empty() {
            group.to_string()
        } else {
            format!("{group}:{artifact}")
        };
        let pom = format!(
            "<project><dependencies><dependency>\n  <groupId>{group}</groupId>\n  \
             <artifactId>{artifact_id}</artifactId>\n</dependency></dependencies></project>"
        );
        assert_eq!(
            signals(&[("pom.xml", &pom)]),
            vec![signal("pom.xml", &shown, Dependency)],
            "{group} (pom)"
        );
        let gradle =
            format!("dependencies {{\n    implementation(\"{group}:{artifact_id}:1.0\")\n}}\n");
        assert_eq!(
            signals(&[("build.gradle.kts", &gradle)]),
            vec![signal("build.gradle.kts", &shown, Dependency)],
            "{group} (gradle)"
        );
        if artifact.is_empty() {
            let sbt = format!("libraryDependencies += \"{group}\" % \"{artifact_id}\" % \"1.0\"\n");
            assert_eq!(
                signals(&[("build.sbt", &sbt)]),
                vec![signal("build.sbt", &shown, Dependency)],
                "{group} (sbt)"
            );
        } else {
            // A row with an artifact prefix does not arm on another artifact of the same group.
            let other = format!(
                "<dependency><groupId>{group}</groupId><artifactId>other</artifactId></dependency>"
            );
            assert!(signals(&[("pom.xml", &other)]).is_empty(), "{group}");
        }
    }
}

#[test]
fn every_nuget_package_arms_ai_app_and_a_package_below_it_counts() {
    for id in NUGET_PACKAGES {
        for (path, tag) in [
            ("src/App.csproj", "PackageReference Include"),
            ("src/App.fsproj", "PackageReference Include"),
            ("src/App.vbproj", "PackageReference Update"),
            ("Directory.Packages.props", "PackageVersion Include"),
        ] {
            let content = format!(
                "<Project><ItemGroup><{tag}=\"{id}\" Version=\"1\" /></ItemGroup></Project>"
            );
            assert_eq!(
                signals(&[(path, &content)]),
                vec![signal(path, id, Dependency)],
                "{id} in {path}"
            );
        }
        let below = format!("{id}.extensions");
        let content = format!("<Project><PackageReference Include=\"{below}\" /></Project>");
        assert_eq!(
            signals(&[("App.csproj", &content)]),
            vec![signal("App.csproj", &below, Dependency)],
            "{below}"
        );
        // A longer name is another package, unless a shorter row is a dotted prefix of it
        // (`anthropic.sdkish` sits below `anthropic`).
        let longer = format!("{id}ish");
        let below_another = NUGET_PACKAGES
            .iter()
            .any(|p| longer.starts_with(&format!("{p}.")));
        if !below_another {
            let look_alike =
                format!("<Project><PackageReference Include=\"{longer}\" /></Project>");
            assert!(signals(&[("App.csproj", &look_alike)]).is_empty(), "{id}");
        }
    }
}

#[test]
fn every_gem_arms_ai_app() {
    for gem in GEMS {
        for quote in ['"', '\''] {
            let content =
                format!("source 'https://rubygems.org'\ngem {quote}{gem}{quote}, '~> 1'\n");
            assert_eq!(
                signals(&[("Gemfile", &content)]),
                vec![signal("Gemfile", gem, Dependency)],
                "{gem}"
            );
        }
    }
}

#[test]
fn every_npm_cdn_arms_ai_app() {
    for cdn in NPM_CDNS {
        let content = format!("import OpenAI from \"{cdn}openai@4.52.0\";\n");
        let shown = format!("{}openai", cdn.trim_start_matches("https://"));
        assert_eq!(
            signals(&[("supabase/functions/x/index.ts", &content)]),
            vec![signal("supabase/functions/x/index.ts", &shown, DenoImport)],
            "{cdn}"
        );
        let look_alike = format!("import x from \"{cdn}openai-notes@1\";\n");
        assert!(
            signals(&[("supabase/functions/x/index.ts", &look_alike)]).is_empty(),
            "{cdn}"
        );
    }
}

/// A URL in which the row's needle names the whole host (or, for a suffix row, the end of one),
/// and the host the signal shows for it.
fn provider_url(needle: &str, kind: HostMatch) -> (String, String) {
    match kind {
        HostMatch::Exact => (format!("https://{needle}/v1/x"), needle.to_string()),
        HostMatch::Suffix => {
            let host = format!("acme-1{needle}");
            (format!("https://{host}/v1/x"), host)
        }
        HostMatch::Between(tail) => {
            let host = format!("{needle}eu-west-2{tail}");
            (format!("https://{host}/model/x"), host)
        }
    }
}

#[test]
fn every_provider_host_arms_ai_app_and_cites_its_source() {
    for (needle, kind, source) in PROVIDER_HOSTS {
        assert!(source.starts_with("https://"), "{needle}: {source}");
        let (url, host) = provider_url(needle, *kind);
        let content = format!("const r = await fetch(\"{url}\");\n");
        assert_eq!(
            signals(&[("src/ai.ts", &content)]),
            vec![signal("src/ai.ts", &host, ProviderHost)],
            "{needle}"
        );
        // The host followed by another label is another host.
        let longer = url.replacen(&host, &format!("{host}.example.org"), 1);
        let content = format!("const r = await fetch(\"{longer}\");\n");
        assert!(signals(&[("src/ai.ts", &content)]).is_empty(), "{longer}");
    }
}

/// Every language whose strings are searched: a host in a string arms, the same host in that
/// language's comment does not.
#[test]
fn every_source_language_finds_a_host_in_a_string_and_not_in_a_comment() {
    let url = "https://api.anthropic.com/v1/messages";
    for (ext, string, comments) in [
        ("ts", "\"", &["//", "/*"][..]),
        ("tsx", "'", &["//", "/*"]),
        ("js", "`", &["//", "/*"]),
        ("jsx", "\"", &["//"]),
        ("mjs", "'", &["//"]),
        ("cjs", "\"", &["//"]),
        ("mts", "\"", &["//"]),
        ("cts", "\"", &["//"]),
        ("dart", "'", &["//", "/*"]),
        ("go", "\"", &["//", "/*"]),
        ("rs", "\"", &["//", "/*"]),
        ("java", "\"", &["//", "/*"]),
        ("kt", "\"", &["//", "/*"]),
        ("cs", "\"", &["//", "/*"]),
        ("swift", "\"", &["//", "/*"]),
        ("c", "\"", &["//", "/*"]),
        ("cpp", "\"", &["//", "/*"]),
        ("h", "\"", &["//", "/*"]),
        ("php", "'", &["//", "#", "/*"]),
        ("py", "'", &["#"]),
        ("rb", "\"", &["#"]),
    ] {
        let path = format!("src/client.{ext}");
        let code = format!("x = {string}{url}{string}\n");
        assert_eq!(
            signals(&[(&path, &code)]),
            vec![signal(&path, "api.anthropic.com", ProviderHost)],
            "{ext}"
        );
        for opener in comments {
            let close = if *opener == "/*" { " */" } else { "" };
            let comment = format!("{opener} x = \"{url}\"{close}\ny = 1\n");
            assert!(signals(&[(&path, &comment)]).is_empty(), "{ext} {opener}");
        }
    }
    // A Python or Ruby block string is skipped like a comment (a docstring or a prompt), and a
    // character literal in a C-like language does not open a string.
    assert!(signals(&[("app/ai.py", &format!("\"\"\"Calls {url}.\"\"\"\nx = 1\n"))]).is_empty());
    assert_eq!(
        signals(&[(
            "src/main.rs",
            &format!("let q = '\"'; let u = \"{url}\";\n")
        )]),
        vec![signal("src/main.rs", "api.anthropic.com", ProviderHost)]
    );
    // Shell scripts, notebooks, YAML and `.env` files are not searched.
    for path in ["deploy.sh", "nb.ipynb", "config.yaml", ".env"] {
        assert!(
            signals(&[(path, &format!("URL=\"{url}\"\n"))]).is_empty(),
            "{path}"
        );
    }
}

/// #723's edge function case in the keyed sample app (`acme-ai-sample`, case
/// `edge-function-provider-fetch`): a Supabase edge function that calls a model API over plain
/// HTTP, with no SDK import and no dependency entry, arms the family through the real file reader
/// and names its file. Other stories add their own files to the sample, so this asserts only this
/// case's signal.
#[test]
fn the_sample_apps_edge_function_arms_ai_app_by_its_provider_call() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../checks/tests/fixtures/acme-ai-sample");
    let extracted =
        crate::onboard::read_local_repo_files(&root, &crate::onboard::scope::RepoScope::none())
            .unwrap();
    let manifests =
        crate::onboard::files::read_for_ai_detection(&root, &extracted.ai_detection_only);
    let stack =
        super::detect_stack_with_ai_manifests("acme/acme-ai-sample", &extracted.files, &manifests);
    let case = signal(
        "supabase/functions/greeting/index.ts",
        "api.openai.com",
        ProviderHost,
    );
    assert!(stack.ai_signals.contains(&case), "{stack:?}");
    assert!(stack.frameworks.iter().any(|f| f == "AI app"), "{stack:?}");
}
