//! Stack detection and rule-proposal functions: detect languages/frameworks from
//! a repo's files and propose a starter ruleset from findings and corpus.

use super::{Finding, ProposedRule, RepoStack, RuleOptionView, RuleSourceView, AUDIT_RULES};

use super::audit::title_for;
use crate::feature_flags::LanguageParking;
use camerata_api_types::parked_languages::SwitchableLanguage;

#[cfg(test)]
mod ai_detect_tests;
#[cfg(test)]
mod ai_reader_tests;
#[cfg(test)]
mod ai_signal_tests;
mod db_libraries;
#[cfg(test)]
mod db_library_inspection_tests;
#[cfg(test)]
mod db_library_tests;
#[cfg(test)]
mod general_rules_tests;
mod platform_files;
#[cfg(test)]
mod rule_apps_tests;
#[cfg(test)]
mod rule_reach_tests;

/// Map a file extension to a language label.
pub(crate) fn lang_for_ext(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "rs" => "Rust",
        "ts" | "tsx" | "mts" | "cts" => "TypeScript",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "py" => "Python",
        "go" => "Go",
        "cs" => "C#",
        "java" => "Java",
        "kt" => "Kotlin",
        "rb" => "Ruby",
        "php" => "PHP",
        "swift" => "Swift",
        "dart" => "Dart",
        "c" | "h" => "C",
        "cpp" => "C++",
        "sql" => "SQL",
        _ => return None,
    })
}

/// Non-blank lines in `content`: a counted line, as [`super::count::counted_lines`] (the one
/// implementation) counts it, shared by the inspection's volume figures and `camerata count`.
pub(crate) fn non_blank_lines(content: &str) -> usize {
    super::count::counted_lines(content)
}

/// Non-blank source lines in `files`, split by language via [`lang_for_ext`], plus the grand
/// total across EVERY file — recognized-language extension or not, matching `code_chars`'s
/// all-files scope (a `.yaml`/`.json` config file still counts toward total code volume even
/// though it has no language attribution). P6 (2026-09-29): real numbers only — every count
/// here is `content.lines().filter(not blank).count()` on the exact files the scan already
/// read (after noise-pruning), never a synthetic average-bytes-per-line guess. Callers merge
/// the returned per-language map across repos before finalizing into a sorted
/// `Vec<super::LanguageVolume>`.
pub(crate) fn count_source_lines(
    files: &[(String, String)],
) -> (usize, std::collections::BTreeMap<String, usize>) {
    let mut by_lang: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut total = 0usize;
    for (path, content) in files {
        let lines = non_blank_lines(content);
        total += lines;
        if let Some(lang) = lang_for_ext(path) {
            *by_lang.entry(lang.to_string()).or_insert(0) += lines;
        }
    }
    (total, by_lang)
}

/// Detect frameworks from a manifest file's path + content. The tests' view of one file;
/// [`detect_stack`] also keeps the AI evidence.
#[cfg(test)]
pub(crate) fn detect_frameworks(
    path: &str,
    content: &str,
    out: &mut std::collections::BTreeSet<String>,
) {
    detect_frameworks_and_ai(path, content, out, &mut Vec::new());
    let mut databases = db_libraries::DbEvidence::default();
    databases.read(path, content);
    out.extend(databases.labels().into_iter().map(String::from));
}

/// [`detect_frameworks`], also keeping the AI evidence (#370, #723) the file gave in `ai`.
fn detect_frameworks_and_ai(
    path: &str,
    content: &str,
    out: &mut std::collections::BTreeSet<String>,
    ai: &mut Vec<super::AiSignal>,
) {
    let file = path.rsplit_once('/').map(|(_, f)| f).unwrap_or(path);
    let lc = content.to_ascii_lowercase();
    let mut add = |s: &str| {
        out.insert(s.to_string());
    };
    match file {
        "package.json" => {
            if lc.contains("\"next\"") {
                add("Next.js");
            }
            if lc.contains("\"react\"") {
                add("React");
            }
            // Nuxt is Vue; its package brings Vue along, so an app may not name it.
            if lc.contains("\"vue\"") || lc.contains("\"nuxt\"") {
                add("Vue");
            }
            if lc.contains("\"@angular/core\"") {
                add("Angular");
            }
            if lc.contains("\"express\"") {
                add("Express");
            }
            // Nest is a first-class server framework with its own corpus domain
            // (`javascript:nest`, 5 rules). Any `@nestjs/*` package means the repo IS a Nest
            // app; `@nestjs/core` alone would miss a workspace that only pulls in
            // `@nestjs/common` in a given package.json.
            if lc.contains("\"@nestjs/") {
                add("NestJS");
            }
            if lc.contains("redux") {
                add("Redux");
            }
            if lc.contains("\"svelte\"") {
                add("Svelte");
            }
            // Any @supabase/* package (supabase-js, ssr, auth-helpers-*, etc.) means the
            // repo talks to a Supabase project — drive the supabase:* domains below.
            if lc.contains("\"@supabase/") {
                add("Supabase");
            }
            // The Firebase client SDK (`"firebase":`, matched with its colon so `firebase-admin`
            // and `firebase-functions` are matched by their own clauses), the Admin and
            // Functions SDKs, and the framework bindings.
            if lc.contains("\"firebase\":")
                || lc.contains("\"firebase\" :")
                || lc.contains("\"firebase-admin\"")
                || lc.contains("\"firebase-functions\"")
                || lc.contains("\"@react-native-firebase/")
                || lc.contains("\"@angular/fire\"")
                || lc.contains("\"reactfire\"")
                || lc.contains("\"firebaseui\"")
                || lc.contains("\"@firebase/")
            {
                add("Firebase");
            }
        }
        // Flutter: the FlutterFire packages.
        "pubspec.yaml" => {
            if [
                "firebase_core",
                "cloud_firestore",
                "firebase_auth",
                "firebase_storage",
                "firebase_database",
                "cloud_functions",
            ]
            .iter()
            .any(|pkg| lc.contains(pkg))
            {
                add("Firebase");
            }
        }
        _ if platform_files::is_python_manifest(file) => {
            if lc.contains("django") {
                add("Django");
            }
            if lc.contains("flask") {
                add("Flask");
            }
            if lc.contains("fastapi") {
                add("FastAPI");
            }
            // ORM / data layer and validation library — drive the python:* + sql rule
            // domains. SQLAlchemy is the dominant Python ORM (session/scope misuse,
            // N+1 via lazy loading); Pydantic is the typed-model boundary for FastAPI.
            if lc.contains("sqlalchemy") {
                add("SQLAlchemy");
            }
            if lc.contains("pydantic") {
                add("Pydantic");
            }
        }
        // Go modules: the module file is ALSO the dependency manifest, so the per-framework
        // markers below are read from its content exactly like package.json's. Without these,
        // the `go:web` / `go:gorm` / `go:grpc` corpus domains had no detection path at all and
        // their 15 rules could never arm for any repo (W4/A6).
        "go.mod" => {
            add("Go modules");
            // HTTP routers/frameworks → `go:web`. Each is matched on its real module path so a
            // package merely MENTIONING the word (a comment, a vendored path) can't trip it.
            if lc.contains("github.com/gin-gonic/gin") {
                add("Gin");
            }
            if lc.contains("github.com/labstack/echo") {
                add("Echo");
            }
            if lc.contains("github.com/go-chi/chi") {
                add("Chi");
            }
            if lc.contains("github.com/gofiber/fiber") {
                add("Fiber");
            }
            if lc.contains("github.com/gorilla/mux") {
                add("Gorilla Mux");
            }
            // ORM → `go:gorm`.
            if lc.contains("gorm.io/gorm") || lc.contains("github.com/jinzhu/gorm") {
                add("GORM");
            }
            // RPC → `go:grpc`.
            if lc.contains("google.golang.org/grpc") {
                add("gRPC-Go");
            }
        }
        "Cargo.toml" => {
            if lc.contains("dioxus") {
                add("Dioxus");
            }
            if lc.contains("axum") {
                add("Axum");
            }
            if lc.contains("actix") {
                add("Actix");
            }
            if lc.contains("leptos") {
                add("Leptos");
            }
            // The async runtime itself — drives `rust:tokio` (bounded channels, blocking-in-
            // async, std::sync::Mutex across await, JoinSet). Matched the same loose way
            // `axum`/`actix` already are: presence of the crate name in the manifest.
            if lc.contains("tokio") {
                add("Tokio");
            }
            // ORMs / DB layers — drive the SeaORM + SQL rule domains.
            if lc.contains("sea-orm") || lc.contains("sea_orm") || lc.contains("seaorm") {
                add("SeaORM");
            }
            if lc.contains("sqlx") {
                add("sqlx");
            }
            if lc.contains("diesel") {
                add("Diesel");
            }
            // An on-chain Solana program (#856 story 1): its `.rs` files are read under the
            // general Rust rules only, and Coverage says smart contract checks are outside this
            // inspection (`GENERAL_RULES_ONLY_WORDING`).
            if lc.contains("anchor-lang") {
                add(camerata_ui_core::scan::chain_stack::ANCHOR_PROGRAM);
            }
        }
        "Gemfile" => {
            if lc.contains("rails") {
                add("Rails");
            }
        }
        // JVM dependency manifests. These were not matched at ALL before, so the `java:spring`
        // domain (9 rules) had no detection path for any repo (W4/A6).
        "pom.xml" | "build.gradle" | "build.gradle.kts" | "build.sbt" => {
            if lc.contains("org.springframework") || lc.contains("spring-boot") {
                add("Spring");
            }
        }
        _ => {
            if file.ends_with(".csproj") || file.ends_with(".sln") || file.ends_with(".fsproj") {
                add(".NET");
                if lc.contains("microsoft.aspnetcore") {
                    add("ASP.NET");
                }
                // EF Core is the dominant .NET data layer — drives `csharp:efcore` (8 rules
                // that previously had no detection path at all).
                if lc.contains("microsoft.entityframeworkcore") {
                    add("Entity Framework Core");
                }
            }
        }
    }
    // AI use (#370, #723): an AI library in a dependency file, a Deno import of a model SDK or a
    // string literal naming a model provider host. Parsed and matched exactly, never as a bare
    // substring; see the `camerata-ai-detect` crate. Arms the `ai-app` domain through
    // `FRAMEWORK_DOMAINS`, and the evidence goes to `RepoStack::ai_signals` for the inspection
    // setup's "Found in" line.
    let signals = camerata_ai_detect::ai_signals(path, file, content, &lc);
    if !signals.is_empty() {
        add("AI app");
        ai.extend(signals);
    }
    // A blockchain client library in a manifest (#856 story 1). The libraries themselves go to
    // `RepoStack::chain_libraries` through `detect_stack_with_ai_manifests`.
    if !chain_client_libraries(file, &lc).is_empty() {
        add(camerata_ui_core::scan::chain_stack::BLOCKCHAIN_CLIENT);
    }
    // Path/extension signals that aren't keyed on a manifest basename. These are detected by
    // PATH/basename across ANY file (not just manifests), and every match maps to the `iac`
    // or `ci-cd` corpus domain in domains_for_stack. Detection was previously GitHub-Actions-
    // and-Terraform-only, so any other CI/IaC tooling silently produced nothing.
    //
    // Infrastructure-as-code → `iac`:
    if file.ends_with(".tf") || file.ends_with(".tf.json") {
        add("Terraform");
    }
    if file == "terragrunt.hcl" || file.ends_with(".terragrunt.hcl") {
        add("Terragrunt");
    }
    if file.ends_with(".bicep") {
        add("Bicep");
    }
    if file == "Pulumi.yaml" || file == "Pulumi.yml" {
        add("Pulumi");
    }
    // CloudFormation templates declare a format version or AWS::* resource types.
    if (file.ends_with(".yaml") || file.ends_with(".yml") || file.ends_with(".json"))
        && (lc.contains("awstemplateformatversion") || lc.contains("aws::"))
    {
        add("CloudFormation");
    }
    // Supabase: the CLI project config or a migration file under `supabase/` is a
    // reliable structural marker independent of any package.json dependency (a repo
    // can point at a Supabase Postgres instance with only the CLI + raw SQL, no JS
    // client at all). Either marker alone is sufficient.
    if super::files::is_supabase_settings(path) {
        add("Supabase");
    }
    if path.contains("supabase/migrations/") && file.ends_with(".sql") {
        add("Supabase");
    }
    // Firebase: the project config, the rules files and the platform config files are
    // structural markers at any depth (a monorepo keeps one `firebase.json` per app). A `.rules`
    // file also used by other tools (udev, Prometheus alerting) counts only when its content
    // declares a Firebase `service`.
    if matches!(
        file,
        "firebase.json"
            | ".firebaserc"
            | "firestore.rules"
            | "storage.rules"
            | "database.rules.json"
            | "firestore.indexes.json"
            | "google-services.json"
            | "GoogleService-Info.plist"
            | "firebase_options.dart"
    ) || (file.ends_with(".rules")
        && (lc.contains("service cloud.firestore") || lc.contains("service firebase.storage")))
    {
        add("Firebase");
    }
    // Hosting settings, compose files, more CI systems, the settings of AI agents and the other
    // ways to use Supabase.
    for label in platform_files::labels(path, file, &lc) {
        add(label);
    }
    // CI/CD → `ci-cd`:
    if path.contains(".github/workflows/") {
        add("GitHub Actions");
    }
    if file == ".gitlab-ci.yml" || file.ends_with(".gitlab-ci.yml") {
        add("GitLab CI");
    }
    if path.contains(".circleci/") {
        add("CircleCI");
    }
    if file.starts_with("azure-pipelines") && (file.ends_with(".yml") || file.ends_with(".yaml")) {
        add("Azure Pipelines");
    }
    if file == ".travis.yml" {
        add("Travis CI");
    }
    if file == "bitbucket-pipelines.yml" {
        add("Bitbucket Pipelines");
    }
    if file == ".drone.yml" {
        add("Drone CI");
    }
    if file == "Jenkinsfile" || file.starts_with("Jenkinsfile") {
        add("Jenkins");
    }
}

/// Whether AI detection parses `path` as a dependency file (`package.json`, `Pipfile`, `go.mod`,
/// a .NET project file and the rest; `camerata_ai_detect`). The file reader asks this for a file
/// it does not inspect, to name it in `ExtractedRepo::ai_detection_only` (#370).
pub(crate) fn is_ai_dependency_file(path: &str) -> bool {
    camerata_ai_detect::is_dependency_file(path.rsplit_once('/').map(|(_, f)| f).unwrap_or(path))
}

/// The manifests the inspection does not read that stack detection reads for every framework,
/// not for AI and blockchain client detection alone: a `go.mod` names the Go routers and ORMs
/// (`Go modules`, `Gin`, `GORM` and the rest) as a `package.json` names React (#862). Then, in
/// the priority order of #996 item 2, the .NET project and solution files (`.csproj`, `.sln`,
/// `.fsproj`: `.NET`, `ASP.NET` and Entity Framework Core can only fire through them), `Pipfile`
/// (Django, Flask, FastAPI, SQLAlchemy, Pydantic) and `build.sbt` (Spring). An entry starting with
/// `.` is an extension, matched on the file name's end; any other entry is an exact file name.
/// Read for detection only: never inspected, billed, counted or sent to a model. (`pom.xml`, the
/// other manifest #862 names, is an admitted file, so its `Spring` comes through `files`.)
pub(crate) const READ_FOR_FRAMEWORK_DETECTION: &[&str] = &[
    "go.mod",
    ".csproj",
    ".sln",
    ".fsproj",
    "Pipfile",
    "build.sbt",
];

/// Whether stack detection reads `file` (a basename) for every framework
/// ([`READ_FOR_FRAMEWORK_DETECTION`]).
pub(crate) fn is_read_for_framework_detection(file: &str) -> bool {
    READ_FOR_FRAMEWORK_DETECTION
        .iter()
        .any(|entry| match entry.strip_prefix('.') {
            Some(ext) => file
                .rsplit_once('.')
                .is_some_and(|(stem, e)| !stem.is_empty() && e == ext),
            None => file == *entry,
        })
}

/// Whether the walk names `path` for stack detection to open (`ExtractedRepo::ai_detection_only`):
/// a dependency file AI detection parses ([`is_ai_dependency_file`], #370), or a manifest read for
/// framework detection ([`READ_FOR_FRAMEWORK_DETECTION`]: a `.sln` is not a dependency file, but
/// it names a .NET solution, #996 item 2).
pub(crate) fn is_read_for_detection(path: &str) -> bool {
    let file = path.rsplit_once('/').map(|(_, f)| f).unwrap_or(path);
    is_ai_dependency_file(path) || is_read_for_framework_detection(file)
}

/// [`detect_stack`] over the files an inspection reads, plus the dependency files it does not
/// read that the walk named for AI detection only (`ExtractedRepo::ai_detection_only`, opened by
/// `files::read_for_ai_detection`). Those files go to AI detection and blockchain client
/// detection alone: they can add the `AI app` label and its signals and the `Blockchain client`
/// label and its libraries (#856 story 1), never a language or another framework, so a repo with
/// neither gets exactly the stack [`detect_stack`] gives it (#370). The one exception is a file in
/// [`READ_FOR_FRAMEWORK_DETECTION`] (`go.mod`, #862; the .NET project and solution files,
/// `Pipfile` and `build.sbt`, #996), which can add any framework its content names, never a
/// language.
pub fn detect_stack_with_ai_manifests(
    repo: &str,
    files: &[(String, String)],
    ai_manifests: &[(String, String)],
) -> RepoStack {
    let mut languages = std::collections::BTreeSet::new();
    let mut frameworks = std::collections::BTreeSet::new();
    let mut ai_signals = Vec::new();
    let mut chain_libraries: std::collections::BTreeSet<&'static str> =
        std::collections::BTreeSet::new();
    // The JavaScript database libraries (#1735), judged over all files: which database Prisma
    // talks to can stand in another file than its package.
    let mut databases = db_libraries::DbEvidence::default();
    for (path, content) in files {
        databases.read(path, content);
        if let Some(lang) = lang_for_ext(path) {
            languages.insert(lang.to_string());
        }
        detect_frameworks_and_ai(path, content, &mut frameworks, &mut ai_signals);
        let file = path.rsplit_once('/').map(|(_, f)| f).unwrap_or(path);
        chain_libraries.extend(chain_client_libraries(file, &content.to_ascii_lowercase()));
    }
    for (path, content) in ai_manifests {
        let file = path.rsplit_once('/').map(|(_, f)| f).unwrap_or(path);
        let lc = content.to_ascii_lowercase();
        // A Go module file (#862), a .NET project or solution file, a `Pipfile` or a `build.sbt`
        // (#996) is read for framework detection too: its frameworks fire from it as from an
        // admitted manifest. Its AI evidence and its blockchain client libraries come through the
        // same call and the line below.
        if is_read_for_framework_detection(file) {
            detect_frameworks_and_ai(path, content, &mut frameworks, &mut ai_signals);
            chain_libraries.extend(chain_client_libraries(file, &lc));
            continue;
        }
        let signals = camerata_ai_detect::ai_signals(path, file, content, &lc);
        if !signals.is_empty() {
            frameworks.insert("AI app".to_string());
            ai_signals.extend(signals);
        }
        // A `go.mod` or `Pipfile` is read for detection alone, so a blockchain client library
        // named there is found too (#856 story 1).
        let chain = chain_client_libraries(file, &lc);
        if !chain.is_empty() {
            frameworks.insert(camerata_ui_core::scan::chain_stack::BLOCKCHAIN_CLIENT.to_string());
            chain_libraries.extend(chain);
        }
    }
    frameworks.extend(databases.labels().into_iter().map(String::from));
    // The order the inspection setup lists them in: by kind (dependencies first), then file,
    // then library; one entry for each.
    ai_signals.sort_by(|a, b| (a.kind, &a.file, &a.library).cmp(&(b.kind, &b.file, &b.library)));
    ai_signals.dedup();
    RepoStack {
        repo: repo.to_string(),
        languages: languages.into_iter().collect(),
        frameworks: frameworks.into_iter().collect(),
        ai_signals,
        chain_libraries: chain_libraries.into_iter().map(String::from).collect(),
    }
}

/// Detect a repo's stack from its files: languages from extensions, frameworks
/// from manifests. Pure and deterministic.
pub fn detect_stack(repo: &str, files: &[(String, String)]) -> RepoStack {
    detect_stack_with_ai_manifests(repo, files, &[])
}

// ── Blockchain client detection (#856 story 1) ──────────────────────────────────────────────

/// The blockchain client libraries, by the manifest that names them: the manifest's file name,
/// the package as the manifest writes it (lowercase) and the library as the stack row shows it.
/// One table for every manifest, so a library is added in one place. A `package.json` names the
/// package as a dependency key (`"ethers": "^6"`); a Python manifest as a requirement (`web3>=6`,
/// `"web3>=6"`, `web3 = "^6"`); a `go.mod` by its module path.
const CHAIN_CLIENT_LIBRARIES: &[(&[&str], &str, &str)] = &[
    (&["package.json"], "ethers", "ethers"),
    (&["package.json"], "viem", "viem"),
    (&["package.json"], "web3", "web3"),
    (&["package.json"], "wagmi", "wagmi"),
    (&["package.json"], "@solana/web3.js", "@solana/web3.js"),
    (&["package.json"], "@solana/kit", "@solana/kit"),
    (&["package.json"], "@coral-xyz/anchor", "@coral-xyz/anchor"),
    (
        &["requirements.txt", "pyproject.toml", "Pipfile"],
        "web3",
        "web3.py",
    ),
    (
        &["go.mod"],
        "github.com/ethereum/go-ethereum",
        "go-ethereum",
    ),
];

/// The blockchain client libraries the manifest `file` (lowercased content `lc`) names, as the
/// stack row shows them, in [`CHAIN_CLIENT_LIBRARIES`] order. Empty for any other file.
pub(crate) fn chain_client_libraries(file: &str, lc: &str) -> Vec<&'static str> {
    let requirements = file.starts_with("requirements") && file.ends_with(".txt");
    CHAIN_CLIENT_LIBRARIES
        .iter()
        .filter(|(files, _, _)| {
            files.contains(&file) || (requirements && files.contains(&"requirements.txt"))
        })
        .filter(|(_, package, _)| match file {
            "package.json" => names_json_key(lc, package),
            "go.mod" => lc.contains(package),
            _ => names_python_requirement(lc, package),
        })
        .map(|(_, _, shown)| *shown)
        .collect()
}

/// Whether `lc` has `"<key>"` followed by a colon: a dependency key, never a keyword or a value.
fn names_json_key(lc: &str, key: &str) -> bool {
    let quoted = format!("\"{key}\"");
    lc.match_indices(&quoted)
        .any(|(at, _)| lc[at + quoted.len()..].trim_start().starts_with(':'))
}

/// Whether `lc` names the Python package `name` as a whole requirement: not inside a longer name
/// (`web3-utils`, `myweb3`), whatever version, extra or marker follows.
fn names_python_requirement(lc: &str, name: &str) -> bool {
    let part_of_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    lc.match_indices(name).any(|(at, _)| {
        let before = lc[..at].chars().next_back();
        let after = lc[at + name.len()..].chars().next();
        !before.is_some_and(part_of_name) && !after.is_some_and(part_of_name)
    })
}

/// The `<lang>:testing` corpus domain for a detected language, if one exists. Idiomatic
/// testing conventions apply to any repo in that language, so they are suggested whenever
/// that language is present (every codebase has tests).
fn testing_domain_for_language(lang: &str) -> Option<&'static str> {
    Some(match lang {
        "JavaScript" | "TypeScript" => "javascript:testing",
        "Rust" => "rust:testing",
        "Python" => "python:testing",
        "Go" => "go:testing",
        "Java" => "java:testing",
        "C#" => "csharp:testing",
        "Ruby" => "ruby:testing",
        _ => return None,
    })
}

// ── The stack → corpus-domain mapping tables (Pass-1 W4, requirement H1 / finding A6) ───────
//
// `domains_for_stack` used to be a hand-written `match` with one arm per language and one per
// framework. That shape had no way to answer the only question H1 actually cares about — "can
// EVERY domain in the corpus be emitted by SOME stack?" — because the answer was spread across
// ~40 unrelated match arms with no enumerable union. 94 of 417 rules (23%) sat in corpus folders
// (`javascript/angular`, `javascript/vue`, `javascript/nest`, `rust/axum`, `rust/tokio`,
// `rust/sqlx`, `go/web`, `go/gorm`, `go/grpc`, `java/spring`, `ruby/rails`,
// `csharp/aspnetcore`, `csharp/efcore`, `concurrency`, `integration`, `process`) that no arm
// ever named, so they could never arm for ANY repo, ever.
//
// The GENERAL fix is not "add 16 more match arms" — that is the same defect with a bigger
// surface, and the next corpus folder someone adds is orphaned again the same silent way. It is
// to make the mapping DECLARATIVE DATA with a single computable union
// ([`emittable_domains`]), and then gate the build on `corpus domains ⊆ emittable domains`
// (`req_h1_every_corpus_domain_is_emittable_by_some_stack`) plus a per-domain witness repo that
// proves the DETECTION half too (`req_a6_every_corpus_domain_has_a_detectable_witness_repo`).
// With those two gates, adding a `crates/rules/principles/<x>/` folder without wiring its
// detection FAILS THE BUILD instead of silently shipping ~N unrunnable rules.

/// Corpus domains emitted for EVERY repo regardless of stack, because their rules are about
/// facts that are true of any code repository:
/// - `testing` — the cross-language test-pyramid/AAA/determinism principles.
/// - `process` — commit-message, branch-naming and work-item-link hygiene.
/// - `concurrency` — today a single rule about the PR template carrying a concurrency story
///   (`PROC-PR-CONCURRENCY-1`); a process fact, not a language fact.
pub(crate) const ALWAYS_ON_DOMAINS: &[&str] = &["testing", "process", "concurrency"];

/// Corpus domains the proposal pipeline selects WITHOUT consulting `domains_for_stack` at all,
/// so their absence from a repo's domain list is CORRECT, not an orphan:
/// - `universal` — `propose_corpus_rules` binds every `universal` rule to all repos by id.
/// - `agentic` — always recommended by design (it governs how the AI fleet builds, which is
///   independent of the scanned stack); see `propose_corpus_rules`'s `r.domain == "agentic"`.
///
/// [`emittable_domains`] includes these so the H1 gate measures "can this rule ever be
/// selected" rather than the narrower "does `domains_for_stack` name it".
#[cfg(test)]
pub(crate) const PIPELINE_SELECTED_DOMAINS: &[&str] = &["universal", "agentic"];

/// Corpus domains implied by the presence of `api-layer` — i.e. any repo with a backend API
/// surface:
/// - `permissions` — an app with an API almost certainly enforces authorization.
///
/// Whether the two sides of a call, an event or a guarded action agree (formerly the domain
/// `integration`) is asked by rules of `api-layer` and `permissions` since December 2026.
pub(crate) const API_SURFACE_DOMAINS: &[&str] = &["permissions"];

/// LANGUAGE → corpus domains. The `<lang>:testing` domain is added separately by
/// [`testing_domain_for_language`] (kept apart because it is keyed on the same label but is a
/// different KIND of claim — "this language has an idiomatic testing corpus").
const LANGUAGE_DOMAINS: &[(&str, &[&str])] = &[
    // The corpus has a `javascript` family (javascript, javascript:typescript, :react,
    // :redux, :express, :next, :nest, :vue, :angular). Map the language to its own domain so
    // those baseline rules are suggested; the child → parent expansion in `domains_for_stack`
    // adds plain `javascript` whenever a `javascript:*` framework domain is present.
    ("JavaScript", &["javascript", "fullstack", "api-layer"]),
    (
        "TypeScript",
        &["javascript:typescript", "fullstack", "api-layer"],
    ),
    ("Rust", &["rust", "api-layer"]),
    // Python is overwhelmingly a backend/data-layer language: its own `python` baseline domain
    // (typing/idiom/web-API rules), the cross-language `api-layer` architecture rules, and the
    // generic `sql` rules (raw SQL via f-string is a textbook Python footgun the deterministic
    // floor catches). Framework specifics (FastAPI/Django/Flask/SQLAlchemy) come from
    // `FRAMEWORK_DOMAINS` as `python:*` child domains.
    ("Python", &["python", "api-layer", "sql"]),
    // A repo with hand-written .sql files clearly has a SQL surface.
    ("SQL", &["sql"]),
    // The remaining corpus-backed backend languages each own a baseline domain. These were
    // previously reached only as a SIDE EFFECT of the `<lang>:testing` child → parent
    // expansion, which worked but meant the baseline domain's presence depended on an
    // unrelated table — stated outright here instead.
    ("Go", &["go", "api-layer"]),
    ("Java", &["java", "api-layer"]),
    ("C#", &["csharp", "api-layer"]),
    ("Ruby", &["ruby", "api-layer"]),
];

/// Domains for a language with no [`LANGUAGE_DOMAINS`] row (Kotlin, PHP, Swift, C, C++): the
/// cross-language API-layer architecture rules, which is what the old `_ =>` arm did.
const DEFAULT_LANGUAGE_DOMAINS: &[&str] = &["api-layer"];

/// FRAMEWORK (as labelled by [`detect_frameworks`]) → corpus domains. Every label this table
/// names must be producible by `detect_frameworks` for SOME input — proved by
/// `req_a6_every_framework_label_in_the_mapping_table_is_detectable`, so a row can never claim
/// a domain is reachable via a framework nothing detects.
const FRAMEWORK_DOMAINS: &[(&str, &[&str])] = &[
    // ── Rust ────────────────────────────────────────────────────────────────────────────────
    ("Dioxus", &["rust:dioxus", "ui"]),
    ("Leptos", &["ui"]),
    ("Axum", &["rust:axum", "api-layer"]),
    ("Actix", &["api-layer"]),
    // The async runtime: bounded channels, blocking-in-async, std::sync::Mutex across await.
    ("Tokio", &["rust:tokio"]),
    // SeaORM is the only data layer that maps to the SeaORM-specific domain (`rust:seaorm`
    // holds entity-pattern + SeaORM-raw-SQL rules). Diesel is NOT SeaORM — proposing
    // entity/SeaORM rules for a Diesel repo is a misfire (#52). sqlx now has its OWN domain
    // (`rust:sqlx`: compile-checked queries, pool sizing, explicit transactions) rather than
    // being folded in with Diesel. Both still get the generic SQL + migration-hygiene rules.
    ("SeaORM", &["rust:seaorm", "sql", "ci-cd"]),
    ("sqlx", &["rust:sqlx", "sql", "ci-cd"]),
    ("Diesel", &["sql", "ci-cd"]),
    // ── JavaScript / TypeScript ─────────────────────────────────────────────────────────────
    ("Next.js", &["javascript:next", "fullstack", "ui"]),
    ("React", &["javascript:react", "ui", "fullstack"]),
    ("Redux", &["javascript:redux", "fullstack"]),
    ("Vue", &["javascript:vue", "ui", "fullstack"]),
    ("Angular", &["javascript:angular", "ui", "fullstack"]),
    // Svelte has no corpus domain of its own yet; it still gets the cross-framework UI rules.
    ("Svelte", &["ui", "fullstack"]),
    ("Express", &["javascript:express", "api-layer"]),
    ("NestJS", &["javascript:nest", "api-layer"]),
    // Database libraries (#1735), found by `db_libraries`: the ones over tables get the database
    // rules, as SeaORM, SQLAlchemy and GORM do. A document database gets only the rules that make
    // sense without tables.
    ("Prisma", &["sql"]),
    ("Drizzle", &["sql"]),
    ("TypeORM", &["sql"]),
    ("Sequelize", &["sql"]),
    ("Knex", &["sql"]),
    ("Kysely", &["sql"]),
    ("MikroORM", &["sql"]),
    ("node-postgres", &["sql"]),
    ("Postgres.js", &["sql"]),
    ("mysql", &["sql"]),
    ("mysql2", &["sql"]),
    ("better-sqlite3", &["sql"]),
    ("Prisma on MongoDB", &[db_libraries::DOCUMENT_DOMAIN]),
    ("MikroORM on MongoDB", &[db_libraries::DOCUMENT_DOMAIN]),
    ("Mongoose", &[db_libraries::DOCUMENT_DOMAIN]),
    ("MongoDB driver", &[db_libraries::DOCUMENT_DOMAIN]),
    ("Firestore", &[db_libraries::DOCUMENT_DOMAIN]),
    // No rules yet, so Coverage names it.
    ("Neo4j driver", &[]),
    // ── Python ──────────────────────────────────────────────────────────────────────────────
    // Each web framework maps to its `python:*` child domain (which pulls in the `python`
    // baseline via the child → parent expansion) plus the cross-language `api-layer` rules.
    ("FastAPI", &["python:fastapi", "api-layer"]),
    ("Django", &["python:django", "api-layer"]),
    ("Flask", &["python:flask", "api-layer"]),
    // SQLAlchemy is a Python data layer: `python` baseline plus generic SQL + migration
    // hygiene (same shape as sqlx/Diesel). Pydantic is the typed-model boundary library.
    ("SQLAlchemy", &["python", "sql", "ci-cd"]),
    ("Pydantic", &["python"]),
    // ── Go ──────────────────────────────────────────────────────────────────────────────────
    ("Gin", &["go:web", "api-layer"]),
    ("Echo", &["go:web", "api-layer"]),
    ("Chi", &["go:web", "api-layer"]),
    ("Fiber", &["go:web", "api-layer"]),
    ("Gorilla Mux", &["go:web", "api-layer"]),
    ("GORM", &["go:gorm", "sql", "ci-cd"]),
    ("gRPC-Go", &["go:grpc", "api-layer"]),
    // ── JVM ─────────────────────────────────────────────────────────────────────────────────
    ("Spring", &["java:spring", "api-layer"]),
    // ── .NET ────────────────────────────────────────────────────────────────────────────────
    ("ASP.NET", &["csharp:aspnetcore", "api-layer"]),
    ("Entity Framework Core", &["csharp:efcore", "sql", "ci-cd"]),
    // ── Ruby ────────────────────────────────────────────────────────────────────────────────
    ("Rails", &["ruby:rails", "api-layer"]),
    // ── Supabase ────────────────────────────────────────────────────────────────────────────
    // Every `supabase:*` child domain in the corpus (crates/rules/principles/supabase/{rls,
    // auth,secrets,storage,database-functions,exposure,realtime}/), plus `sql` since migrations
    // are raw SQL. `propose_corpus_rules` matches on EXACT domain string (repo domain ==
    // rule.domain), so the parent `supabase` alone would match nothing — every rule's domain is
    // a `supabase:<area>` leaf. Each leaf is listed explicitly; a new `supabase/<area>/` folder
    // with no row here fails `req_h1_every_corpus_domain_is_emittable_by_some_stack`.
    (
        "Supabase",
        &[
            "supabase:rls",
            "supabase:auth",
            "supabase:secrets",
            "supabase:storage",
            "supabase:database-functions",
            "supabase:exposure",
            "supabase:realtime",
            "sql",
        ],
    ),
    // ── Firebase ────────────────────────────────────────────────────────────────────────────
    // One flat `firebase` domain holds every Firebase rule (the Functions rules reach JS/TS repos
    // only through this row; they carry no `extra_domains`, so a plain Express app never sees them).
    ("Firebase", &["firebase"]),
    // ── AI ──────────────────────────────────────────────────────────────────────────────────
    // A model SDK, agent framework, vector store, Hugging Face or MCP library in a dependency
    // file, a Deno import of one or a call to a model provider host (`camerata_ai_detect`). The
    // `ai-app` rules are about AI features in the client's own product code, so they apply to no
    // other repo.
    ("AI app", &["ai-app"]),
    // `.mcp.json`, `.claude/settings.json` and their like, in any repository.
    (
        "AI agent settings",
        &[platform_files::AGENT_SETTINGS_DOMAIN],
    ),
    // ── Infrastructure-as-code → `iac` ──────────────────────────────────────────────────────
    // The one general rule on infrastructure files also covers CI workflows, so the CI platforms
    // below name `iac` too. The eight Terraform security rules live in `iac:terraform`, so a Bicep, Pulumi or
    // CloudFormation repo never selects (or counts) them.
    ("Terraform", &["iac", "iac:terraform"]),
    ("Terragrunt", &["iac", "iac:terraform"]),
    ("Bicep", &["iac"]),
    ("Pulumi", &["iac"]),
    ("CloudFormation", &["iac"]),
    ("AWS CDK", &["iac"]),
    ("Kubernetes", &["iac"]),
    ("Docker Compose", &["iac"]),
    // `fly.toml`, `render.yaml`, `vercel.json`, `supabase/config.toml` and their like.
    ("Hosting settings", &["iac"]),
    // ── CI/CD platforms → `ci-cd` ───────────────────────────────────────────────────────────
    ("GitHub Actions", &["ci-cd", "iac"]),
    ("GitLab CI", &["ci-cd", "iac"]),
    ("CircleCI", &["ci-cd", "iac"]),
    ("Azure Pipelines", &["ci-cd", "iac"]),
    ("Travis CI", &["ci-cd", "iac"]),
    ("Bitbucket Pipelines", &["ci-cd", "iac"]),
    ("Drone CI", &["ci-cd", "iac"]),
    ("Jenkins", &["ci-cd", "iac"]),
    ("Gitea Actions", &["ci-cd", "iac"]),
    ("Forgejo Actions", &["ci-cd", "iac"]),
    ("Buildkite", &["ci-cd", "iac"]),
    ("Woodpecker CI", &["ci-cd", "iac"]),
];

/// The PARENT of every namespaced domain in `domains`, added in place. A child domain ALWAYS
/// implies its parent: recommending `javascript:next` without `javascript` is incoherent (the
/// framework rules sit on top of the language baseline) and reads as a bug in the UI (child
/// ticked, parent not).
fn expand_parent_domains(domains: &mut std::collections::BTreeSet<&'static str>) {
    // The split borrows from the 'static keys, so the parent stays `&'static str`.
    let parents: Vec<&'static str> = domains
        .iter()
        .filter_map(|d| d.split_once(':').map(|(p, _)| p))
        .collect();
    for p in parents {
        domains.insert(p);
    }
}

/// EVERY corpus domain [`domains_for_stack`] can emit, across all possible stacks, PLUS the
/// domains the proposal pipeline selects without it ([`PIPELINE_SELECTED_DOMAINS`]).
///
/// This is the union the H1 build gate diffs the real corpus against: a domain present under
/// `crates/rules/principles/` but absent here is a rule family that can never arm for any repo
/// — the A6 defect class. Derived from the SAME tables `domains_for_stack` reads, so the two
/// can never drift; the gate is still load-bearing because the thing it compares against (the
/// corpus folder layout) is independent data this file knows nothing about.
#[cfg(test)]
pub(crate) fn emittable_domains() -> std::collections::BTreeSet<&'static str> {
    let mut domains: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
    domains.extend(ALWAYS_ON_DOMAINS.iter().copied());
    domains.extend(PIPELINE_SELECTED_DOMAINS.iter().copied());
    domains.extend(API_SURFACE_DOMAINS.iter().copied());
    domains.extend(DEFAULT_LANGUAGE_DOMAINS.iter().copied());
    for (_, ds) in LANGUAGE_DOMAINS {
        domains.extend(ds.iter().copied());
    }
    for (_, ds) in FRAMEWORK_DOMAINS {
        domains.extend(ds.iter().copied());
    }
    for lang in LANGUAGE_DOMAINS.iter().map(|(l, _)| *l) {
        if let Some(t) = testing_domain_for_language(lang) {
            domains.insert(t);
        }
    }
    expand_parent_domains(&mut domains);
    domains
}

/// Every framework label [`FRAMEWORK_DOMAINS`] maps. Used by the witness gate to assert each
/// one is actually producible by [`detect_frameworks`] — a mapping row for a label nothing
/// detects would make `emittable_domains` claim reachability it does not have.
#[cfg(test)]
pub(crate) fn mapped_framework_labels() -> Vec<&'static str> {
    FRAMEWORK_DOMAINS.iter().map(|(fw, _)| *fw).collect()
}

// ── Stacks with no rule group of their own (#855) ───────────────────────────────────────────

/// The UI groups every UI framework shares (`ui`, `fullstack`): a framework that maps to these
/// alone has no rule group of its own.
const CROSS_FRAMEWORK_DOMAINS: &[&str] = &["ui", "fullstack"];

/// Domains that have a mapping row and a witness but no corpus folder yet, because the first
/// rule of the family has not landed. Exempt from the "no witness names a domain the corpus
/// does not have" gate in the tests, and
/// `req_a6_a_domain_awaiting_its_first_rule_is_removed_from_the_exemption_once_it_has_one` fails
/// the build when the corpus gains the folder, so the exemption cannot outlive its reason. A
/// stack whose only own domain is listed here has no rules of its own yet, so Coverage says it
/// was read under the general rules only (#855) until the first rule lands.
/// Empty: `ai-app` (epic #369) left it with its first rule, #371.
pub(crate) const DOMAINS_AWAITING_FIRST_RULE: &[&str] = &[];

/// Labels that say how a repo is built, not what code is read: the language beside them carries
/// the rules (Go for `Go modules`, C# for `.NET`), so they never get a "general rules only" line.
const BUILD_MARKER_LABELS: &[&str] = &["Go modules", ".NET"];

/// The stacks whose "general rules only" sentence is worded for them (#856 story 1), kept next to
/// their detection: the label and what follows the name. Every other stack with no rule group of
/// its own gets [`general_rules_only_line`]'s plain sentence.
const GENERAL_RULES_ONLY_WORDING: &[(&str, &str)] = &[
    (
        camerata_ui_core::scan::chain_stack::BLOCKCHAIN_CLIENT,
        "read under the general rules only; no blockchain rules yet.",
    ),
    (
        camerata_ui_core::scan::chain_stack::ANCHOR_PROGRAM,
        "read under the general Rust rules only; smart contract checks are outside this \
         inspection.",
    ),
];

/// Whether `domain` is a rule group no single stack owns: one a language with no row of its own
/// gets ([`DEFAULT_LANGUAGE_DOMAINS`]), one an API surface implies ([`API_SURFACE_DOMAINS`]), one
/// every repo gets ([`ALWAYS_ON_DOMAINS`]) or a shared UI group ([`CROSS_FRAMEWORK_DOMAINS`]).
fn is_general_domain(domain: &str) -> bool {
    [
        DEFAULT_LANGUAGE_DOMAINS,
        API_SURFACE_DOMAINS,
        ALWAYS_ON_DOMAINS,
        CROSS_FRAMEWORK_DOMAINS,
    ]
    .iter()
    .any(|list| list.contains(&domain))
}

/// Whether a detected language or framework has rules of its own: its row in
/// [`LANGUAGE_DOMAINS`] or [`FRAMEWORK_DOMAINS`] names a domain that is not general
/// ([`is_general_domain`]) and has rules ([`DOMAINS_AWAITING_FIRST_RULE`] lists the ones that do
/// not yet). Shared groups such as `sql`, `iac` and `ci-cd` count. Read from the same tables
/// [`domains_for_stack`] reads, so a stack whose domain gains its first rule loses its "general
/// rules only" line with no other change.
fn has_own_rule_group(label: &str, table: &[(&str, &[&str])]) -> bool {
    table
        .iter()
        .find(|(l, _)| *l == label)
        .is_some_and(|(_, domains)| {
            domains
                .iter()
                .any(|d| !is_general_domain(d) && !DOMAINS_AWAITING_FIRST_RULE.contains(d))
        })
}

/// The line Coverage, the pre-start check and `camerata count` print for a stack with no rule
/// group of its own: "Kotlin: read under the general rules only; no rules written for Kotlin
/// yet.", or the stack's own wording ([`GENERAL_RULES_ONLY_WORDING`]). `shown` is the name as the
/// stack row shows it ("Blockchain client (ethers)").
fn general_rules_only_line(label: &str, shown: &str) -> String {
    match GENERAL_RULES_ONLY_WORDING.iter().find(|(l, _)| *l == label) {
        Some((_, rest)) => format!("{shown}: {rest}"),
        None => {
            format!("{shown}: read under the general rules only; no rules written for {shown} yet.")
        }
    }
}

/// The line for a language whose own rules this inspection does not apply (#1787), in the words
/// of [`general_rules_only_line`]: the stack was read under the general rules only.
fn language_off_line(language: &SwitchableLanguage) -> String {
    let name = language.name;
    format!(
        "{name}: read under the general rules only; the rules for {name} were not applied in \
         this inspection."
    )
}

/// One line per detected language, then framework, of `stack` with no rule group of its own
/// (#855), in the stack's order, and before them one per language of the stack that `parking`
/// switches off (#1787). Empty when every detected stack has rules that apply.
pub fn general_rules_only_lines(stack: &RepoStack, parking: &LanguageParking) -> Vec<String> {
    let domains = domains_for_stack(stack);
    let off = parking
        .languages()
        .iter()
        .filter(|l| domains.iter().any(|d| parking.language_of(d) == Some(**l)))
        .map(|l| language_off_line(l));
    let languages = stack
        .languages
        .iter()
        .filter(|l| !has_own_rule_group(l, LANGUAGE_DOMAINS))
        .map(|l| general_rules_only_line(l, l));
    let frameworks = stack
        .frameworks
        .iter()
        .filter(|f| !BUILD_MARKER_LABELS.contains(&f.as_str()))
        .filter(|f| !has_own_rule_group(f, FRAMEWORK_DOMAINS))
        .map(|f| {
            general_rules_only_line(
                f,
                &camerata_ui_core::scan::chain_stack::framework_display(f, &stack.chain_libraries),
            )
        });
    // A wording that names a language's general rules ("the general Rust rules only") does not
    // while they are off.
    let without_the_languages_own = |line: String| {
        parking.languages().iter().fold(line, |line, l| {
            line.replace(&format!("general {} rules", l.name), "general rules")
        })
    };
    off.chain(languages.chain(frameworks).map(without_the_languages_own))
        .collect()
}

/// The corpus domains ONE repo's stack maps to. Used to bind each rule to only the
/// repos whose domain it applies to (minimum domains per repo). Public so a test outside the
/// crate selects rules for a stack the way the scan does (#858).
pub fn domains_for_stack(s: &RepoStack) -> Vec<String> {
    let mut domains: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
    for lang in &s.languages {
        match LANGUAGE_DOMAINS.iter().find(|(l, _)| *l == lang.as_str()) {
            Some((_, ds)) => domains.extend(ds.iter().copied()),
            // A language with no row maps to the cross-language API-layer rules.
            None => domains.extend(DEFAULT_LANGUAGE_DOMAINS.iter().copied()),
        }
        // Suggest the language's idiomatic testing corpus whenever the language is present.
        if let Some(t) = testing_domain_for_language(lang) {
            domains.insert(t);
        }
    }
    for fw in &s.frameworks {
        if let Some((_, ds)) = FRAMEWORK_DOMAINS.iter().find(|(f, _)| *f == fw.as_str()) {
            domains.extend(ds.iter().copied());
        }
    }
    // Domains implied by having a backend API surface at all.
    if domains.contains("api-layer") {
        domains.extend(API_SURFACE_DOMAINS.iter().copied());
    }
    // Principles that hold for every repo whatever its stack.
    domains.extend(ALWAYS_ON_DOMAINS.iter().copied());
    expand_parent_domains(&mut domains);
    domains.into_iter().map(String::from).collect()
}

/// One line for the operator when a JavaScript database library brings `stack` rules and
/// `selected` (upper-case rule ids) holds none of them (#1735). A project saved before the library
/// was recognized keeps its choices, so without this line nothing would say that rules are missing.
///
/// `None` when a rule that only the library brings is selected: then the project was offered them,
/// and leaving one out was the operator's own choice. The same when the repository was offered the
/// group before (it holds SQL files, say). Nothing saved says what a project was offered, so an
/// operator who took out every one of them reads the line too. Its words are true for both.
pub(crate) fn newly_offered_database_rules(
    stack: &RepoStack,
    selected: &std::collections::BTreeSet<String>,
    corpus: &camerata_rules::RuleSet,
) -> Option<String> {
    let (found, others): (Vec<String>, Vec<String>) = stack
        .frameworks
        .iter()
        .cloned()
        .partition(|f| db_libraries::is_db_library(f));
    let before = domains_for_stack(&RepoStack {
        frameworks: others,
        ..stack.clone()
    });
    let now = domains_for_stack(stack);
    let mut brought: Vec<&str> = corpus
        .iter()
        .filter(|r| r.is_auto_recommended() && !r.is_opt_in_only() && r.is_inspectable())
        .filter(|r| {
            let reached_by = |domains: &[String]| {
                r.domain == "universal"
                    || domains.contains(&r.domain)
                    || r.extra_domains.iter().any(|d| domains.contains(d))
            };
            reached_by(&now) && !reached_by(&before)
        })
        .map(|r| r.id.0.as_str())
        .collect();
    if brought.is_empty() || brought.iter().any(|id| selected.contains(*id)) {
        return None;
    }
    brought.sort_unstable();
    let (rules, are, them) = if brought.len() == 1 {
        ("rule", "is", "it")
    } else {
        ("rules", "are", "them")
    };
    Some(format!(
        "{}: this app uses {}, and {} database {rules} for it {are} not part of this inspection: \
         {}. The saved choices of the project are unchanged. To run {them}, choose {them} in Rules.",
        stack.repo,
        found.join(" and "),
        brought.len(),
        brought.join(", "),
    ))
}

/// Propose the starter ruleset from the audit, classified at ALL levels so
/// placement is decided in the brownfield phase. Three tiers: repo-local content
/// rules (mechanical; the CI gate + config installed in each repo, bound to the
/// repos that have the violation); a cross-repo contract rule (only for a
/// multi-repo set; spans all repos at the integration tier, review-tier until the
/// integration gate is built); and a process rule (account-level, the VCS-action
/// gate across all repos' commits/PRs).
pub fn propose_rules(findings: &[Finding], repos: &[String]) -> Vec<ProposedRule> {
    let mut out = Vec::new();

    // 1. Content rules: universal (secrets/SQL/URL apply to ANY repo regardless of
    //    stack), so they bind to ALL scanned repos — they don't add domain
    //    ambiguity. Single-variant, mechanical, the gate lives in each repo.
    for &id in AUDIT_RULES {
        let finding_count = findings.iter().filter(|f| f.rule_id == id).count();
        out.push(ProposedRule {
            id: id.to_string(),
            title: title_for(id),
            kind: "mechanical".to_string(),
            enforcement: "mechanical".to_string(),
            options: Vec::new(),
            default_option: None,
            verification: "draft".to_string(),
            sources: Vec::new(),
            decision_question: None,
            decision_why: None,
            scope: "repo-local".to_string(),
            enforcement_point: "content".to_string(),
            domain: "security".to_string(),
            repos: repos.to_vec(),
            placement: "CI gate + gate config installed in every repo".to_string(),
            finding_count,
            recommended: true,
            // Inline deterministic-floor rules are not corpus-grounded yet.
            is_auto_recommended: false,
        });
    }

    // 2. Cross-repo contract rule: only meaningful when the set has >1 repo.
    if repos.len() > 1 {
        out.push(ProposedRule {
            id: "INTEGRATION-API-CONTRACT-1".to_string(),
            title: "Consumers match producer contracts across the repo set (shapes, \
                    status codes, events)."
                .to_string(),
            // Deterministic enforcement needs the integration gate (designed, not
            // built), so it is review-tier until that lands.
            kind: "review".to_string(),
            enforcement: "structured".to_string(),
            options: Vec::new(),
            default_option: None,
            verification: "draft".to_string(),
            sources: Vec::new(),
            decision_question: None,
            decision_why: None,
            scope: "cross-repo".to_string(),
            enforcement_point: "integration".to_string(),
            repos: repos.to_vec(),
            domain: "integration".to_string(),
            placement: "Integration gate, pre-PR, run across the assembled repo set".to_string(),
            finding_count: 0,
            recommended: true,
            is_auto_recommended: false,
        });
    }

    // 3. Process rule: account-level, all repos' commits/PRs.
    out.push(ProposedRule {
        id: "PROCESS-CONVENTIONAL-COMMIT-1".to_string(),
        title: "Commit subject follows conventional-commits (type: subject).".to_string(),
        kind: "mechanical".to_string(),
        enforcement: "mechanical".to_string(),
        options: Vec::new(),
        default_option: None,
        verification: "draft".to_string(),
        sources: Vec::new(),
        decision_question: None,
        decision_why: None,
        scope: "process".to_string(),
        domain: "process".to_string(),
        enforcement_point: "vcs-action".to_string(),
        repos: repos.to_vec(),
        placement: "VCS-action gate at commit/PR (per account, all repos)".to_string(),
        finding_count: 0,
        recommended: false,
        is_auto_recommended: false,
    });

    out
}

/// Propose corpus rules (the architectural ones that carry ALTERNATIVES) for the
/// detected stacks, each bound to ONLY the repos whose domain it applies to (a
/// universal `*` rule binds to all). The architect can override the binding. Each
/// carries its options + default so the architect chooses which alternative to
/// codify. finding_count is 0: scanning these needs the per-language AST checker
/// (future); the selection is real now.
///
/// `repo_domains` is each repo paired with the corpus domains its stack maps to.
pub async fn propose_corpus_rules(repo_domains: &[(String, Vec<String>)]) -> Vec<ProposedRule> {
    propose_corpus_rules_parked(repo_domains, crate::parked_rules::operator_parking()).await
}

/// [`propose_corpus_rules`] without the rules of the languages `parking` switches off.
pub async fn propose_corpus_rules_parked(
    repo_domains: &[(String, Vec<String>)],
    parking: LanguageParking,
) -> Vec<ProposedRule> {
    let path = camerata_rules::corpus_path();
    if !path.exists() {
        return Vec::new();
    }
    let (set, errs) = camerata_rules::load_corpus_lenient(&path).await;
    crate::log_corpus_load_errors("rule proposal", &errs);
    propose_rules_from_library(&set.parked_by(parking), repo_domains)
}

/// [`propose_corpus_rules`] over a rule library already loaded: every rule of `set`, each with
/// its own title, options and default option, bound and recommended as described there. A rule of
/// a language the library was loaded without ([`camerata_rules::RuleSet::parking`]) is left out.
pub fn propose_rules_from_library(
    set: &camerata_rules::RuleSet,
    repo_domains: &[(String, Vec<String>)],
) -> Vec<ProposedRule> {
    // The union of all repos' domains selects the candidate rules from the corpus.
    let mut all_domains = std::collections::BTreeSet::new();
    for (_, ds) in repo_domains {
        for d in ds {
            all_domains.insert(d.clone());
        }
    }
    let all_repos: Vec<String> = repo_domains.iter().map(|(repo, _)| repo.clone()).collect();
    // ALL corpus rules, not just the domain-matched ones — the architect should see the
    // whole library and the suggested subset in one place. A rule whose domain matches the
    // scanned stack is SUGGESTED (recommended) and pre-bound to its matching repos; the
    // rest are AVAILABLE (recommended=false), bound to all repos so they can still be armed.
    let mut proposed = set
        .iter()
        .filter(|r| set.parked_language(r).is_none())
        .map(|r| {
            let matched_repos: Vec<String> = if r.domain == "universal" {
                all_repos.clone()
            } else {
                // A repo matches when its domain set contains the rule's own folder-derived
                // `domain` OR any of the rule's `extra_domains` (e.g. SUPABASE-FUNC-SEARCH-
                // PATH-1 lives under `supabase:database-functions` but also carries
                // `extra_domains = ["sql"]` so a plain-Postgres repo — no Supabase layout, just
                // hand-written `.sql` — still proposes+arms it; see Rule::extra_domains).
                repo_domains
                    .iter()
                    .filter(|(_, ds)| {
                        ds.iter().any(|d| d == &r.domain || r.extra_domains.iter().any(|ed| ed == d))
                    })
                    .map(|(repo, _)| repo.clone())
                    .collect()
            };
            let suggested = !matched_repos.is_empty();
            let repos = if suggested {
                matched_repos
            } else {
                all_repos.clone()
            };
            (r, repos, suggested)
        })
        .map(|(r, repos, is_suggested)| {
            let options = r
                .options
                .iter()
                .map(|o| RuleOptionView {
                    id: o.id.clone(),
                    label: o.label.clone(),
                    directive: o.directive.clone(),
                    why: o.why.clone(),
                    violates: o.violates,
                })
                .collect();
            let enforcement = r.enforcement.as_str();
            // Both mechanical and architectural tiers carry a deterministic CI-tier check;
            // everything else is human-reviewed.
            let kind = if r.enforcement.is_ci_enforced() {
                "mechanical"
            } else {
                "review"
            };
            // Placement is HONEST per enforcement tier, not a one-size string: mechanical and
            // architectural rules get a deterministic CI-tier check; structured/prose rules are
            // human-reviewed at PR (structured against CONVENTIONS.md, prose as AGENTS.md guidance).
            let placement = match r.enforcement {
                camerata_rules::EnforcementKind::Mechanical => {
                    "Mechanical CI gate (deterministic check) in each repo this rule's domain applies to"
                }
                camerata_rules::EnforcementKind::Architectural => {
                    "Architectural CI gate (deterministic AST/static-analysis check) in each repo this rule's domain applies to"
                }
                camerata_rules::EnforcementKind::Structured => {
                    "Reviewed at PR against CONVENTIONS.md (structured; no mechanical gate)"
                }
                camerata_rules::EnforcementKind::Prose => {
                    "Guidance in AGENTS.md, reviewed at PR (prose; no mechanical gate)"
                }
            };
            let sources = r
                .sources
                .iter()
                .map(|s| RuleSourceView {
                    url: s.url.clone(),
                    title: s.title.clone(),
                    linter: s.linter.clone(),
                })
                .collect();
            ProposedRule {
                id: r.id.0.clone(),
                title: r.title.clone(),
                kind: kind.to_string(),
                enforcement: enforcement.to_string(),
                options,
                default_option: r.default_option.clone(),
                verification: r.verification().to_string(),
                sources,
                decision_question: r.decision_question.clone(),
                decision_why: r.decision_why.clone(),
                scope: "repo-local".to_string(),
                domain: r.domain.clone(),
                enforcement_point: "content".to_string(),
                repos,
                placement: placement.to_string(),
                finding_count: 0,
                // SUGGESTED = the rule's domain matches the scanned stack. AGENTIC rules
                // are ALWAYS suggested by design (they govern how the AI fleet builds,
                // regardless of stack). The rest are available but not recommended here.
                // OPT-IN ONLY rules (e.g. CICD-CODEQL-SECURITY-SCAN-1,
                // CICD-SEMGREP-SECURITY-SCAN-1) are excluded from the "✓ Recommended"
                // badge even when stack-relevant — they are available for opt-in but
                // must not signal "recommended" in the UI.
                recommended: (is_suggested || r.domain == "agentic") && !r.is_opt_in_only(),
                // AUTO-RECOMMENDED (pre-checked) = stack-relevant AND grounded/verified.
                // Stack-relevant means the rule's domain matches the scanned stack (or it's
                // an `agentic` rule, which governs the AI fleet regardless of stack). A
                // grounded rule for a language the repo does NOT use must never be pre-checked
                // (e.g. Go/Ruby/Python rules on a TS/Node repo); and a draft/needs_recheck
                // rule is never pre-checked even when stack-relevant. Without the stack gate,
                // every grounded rule in the whole corpus was auto-recommended on every repo.
                //
                // OPT-IN ONLY rules (e.g. the CI-security Semgrep/CodeQL rules) are NEVER
                // pre-checked, even when grounded and stack-relevant — they still appear in the
                // proposal so the architect can deliberately opt in. `!r.is_opt_in_only()` is the
                // gate that enforces this.
                is_auto_recommended: (is_suggested || r.domain == "agentic")
                    && r.is_auto_recommended()
                    && !r.is_opt_in_only(),
            }
        })
        .collect::<Vec<_>>();
    // Order SUGGESTED rules first, then the rest — grouped by domain, the suggested
    // domains surface at the top.
    proposed.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then_with(|| a.domain.cmp(&b.domain))
    });
    proposed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_for_ext_maps_dart() {
        assert_eq!(lang_for_ext("lib/main.dart"), Some("Dart"));
        assert_eq!(lang_for_ext("lib/Main.DART"), Some("Dart"));
        assert_eq!(lang_for_ext("firestore.rules"), None);
    }

    /// A synthetic repo: `(path, content)` pairs, built the shape `detect_stack` consumes.
    fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect()
    }

    // ── Firebase stack detection (MASTER-SEQUENCE item 24) ──────────────────────────────────

    fn frameworks_of(path: &str, content: &str) -> std::collections::BTreeSet<String> {
        let mut out = std::collections::BTreeSet::new();
        detect_frameworks(path, content, &mut out);
        out
    }

    #[test]
    fn firebase_is_detected_from_each_marker() {
        // Manifest content markers.
        for (path, content) in [
            ("package.json", r#"{"dependencies":{"firebase":"^10.0.0"}}"#),
            (
                "package.json",
                r#"{"dependencies":{"firebase-admin":"12"}}"#,
            ),
            (
                "functions/package.json",
                r#"{"dependencies":{"firebase-functions":"5"}}"#,
            ),
            (
                "package.json",
                r#"{"dependencies":{"@react-native-firebase/app":"20"}}"#,
            ),
            ("package.json", r#"{"dependencies":{"@angular/fire":"18"}}"#),
            ("package.json", r#"{"dependencies":{"reactfire":"4"}}"#),
            ("package.json", r#"{"dependencies":{"firebaseui":"6"}}"#),
            (
                "package.json",
                r#"{"dependencies":{"@firebase/app":"0.10"}}"#,
            ),
            ("pubspec.yaml", "dependencies:\n  firebase_core: ^3.0.0\n"),
            ("pubspec.yaml", "dependencies:\n  cloud_firestore: ^5.0.0\n"),
            ("pubspec.yaml", "dependencies:\n  firebase_auth: ^5.0.0\n"),
            (
                "pubspec.yaml",
                "dependencies:\n  firebase_storage: ^12.0.0\n",
            ),
            (
                "pubspec.yaml",
                "dependencies:\n  firebase_database: ^11.0.0\n",
            ),
            ("pubspec.yaml", "dependencies:\n  cloud_functions: ^5.0.0\n"),
        ] {
            assert!(
                frameworks_of(path, content).contains("Firebase"),
                "{path}: {content}"
            );
        }
        // Path and basename markers, at any depth.
        for path in [
            "firebase.json",
            "apps/web/firebase.json",
            ".firebaserc",
            "firestore.rules",
            "storage.rules",
            "database.rules.json",
            "firestore.indexes.json",
            "android/app/google-services.json",
            "ios/Runner/GoogleService-Info.plist",
            "lib/firebase_options.dart",
        ] {
            assert!(frameworks_of(path, "").contains("Firebase"), "{path}");
        }
        // A renamed rules file is recognised by its service header, never by its name.
        assert!(
            frameworks_of("rules/prod.rules", "service cloud.firestore {\n}\n")
                .contains("Firebase")
        );
        assert!(
            frameworks_of("rules/files.rules", "service firebase.storage {\n}\n")
                .contains("Firebase")
        );
    }

    #[test]
    fn firebase_is_not_detected_from_look_alikes() {
        for (path, content) in [
            ("package.json", r#"{"dependencies":{"express":"4"}}"#),
            (
                "monitoring/alerts.rules",
                "groups:\n- name: a\n  rules: []\n",
            ),
            (
                "etc/udev/70-usb.rules",
                "ACTION==\"add\", SUBSYSTEM==\"usb\"\n",
            ),
            ("pubspec.yaml", "dependencies:\n  http: ^1.0.0\n"),
            ("src/firebase-notes.md", "firebase.json is mentioned here"),
        ] {
            assert!(
                !frameworks_of(path, content).contains("Firebase"),
                "{path} must not look like Firebase"
            );
        }
    }

    #[test]
    fn a_flutter_firebase_repo_is_detected_as_dart_plus_firebase() {
        let stack = detect_stack(
            "acme/app",
            &files(&[
                ("pubspec.yaml", "dependencies:\n  firebase_core: ^3.0.0\n"),
                ("lib/main.dart", "void main() {}\n"),
            ]),
        );
        assert!(stack.languages.contains(&"Dart".to_string()), "{stack:?}");
        assert!(
            stack.frameworks.contains(&"Firebase".to_string()),
            "{stack:?}"
        );
        let domains = domains_for_stack(&stack);
        assert!(domains.contains(&"firebase".to_string()), "{domains:?}");
        // Dart takes the default language row (owner decision 2026-10-25), like Kotlin and Swift.
        assert!(domains.contains(&"api-layer".to_string()), "{domains:?}");
    }

    #[test]
    fn a_plain_node_api_does_not_get_the_firebase_domain() {
        let stack = detect_stack(
            "acme/api",
            &files(&[
                ("package.json", r#"{"dependencies":{"express":"4"}}"#),
                ("src/index.ts", "export {};\n"),
            ]),
        );
        assert!(!domains_for_stack(&stack).contains(&"firebase".to_string()));
    }

    /// Every distinct `domain` present in the REAL shipped corpus, derived the same way
    /// `camerata_rules::load_corpus_lenient` derives it (folder path → `a:b`). Returns `None`
    /// when the bundled corpus isn't checked out, so these gates skip rather than fail in a
    /// corpus-less build — matching `camerata_rules`'s own corpus-gate tests.
    async fn corpus_domains() -> Option<std::collections::BTreeSet<String>> {
        let path = camerata_rules::corpus_path();
        if !path.exists() {
            return None;
        }
        let (set, _errs) = camerata_rules::load_corpus_lenient(&path).await;
        Some(set.iter().map(|r| r.domain.clone()).collect())
    }

    // ── req_h1 / req_a6: the "every rule can run" build gate ────────────────────────────────
    //
    // Requirement H1 (the audit findings tracker): "every rule must be
    // CAPABLE of running. A rule that does not run because it is irrelevant to the scanned
    // stack is CORRECT. A rule that could never run for ANY stack is a DEFECT."
    //
    // Finding A6 was 94 of 417 rules (23%) sitting in corpus folders no `domains_for_stack`
    // arm ever named. The individual mappings are today's instance; THESE TWO GATES are the
    // deliverable, because they make the next instance a build failure:
    //
    //   1. `req_h1_every_corpus_domain_is_emittable_by_some_stack` — the DOMAIN half. Diffs
    //      the corpus folder layout (data this module knows nothing about) against
    //      `emittable_domains()`.
    //   2. `req_a6_every_corpus_domain_has_a_detectable_witness_repo` — the DETECTION half. A
    //      mapping row is worthless if no real repo can produce the framework label it keys
    //      on, so each domain must be reachable end-to-end through the production pipeline
    //      (`detect_stack` → `domains_for_stack`) from a synthetic repo.
    //
    // Gate 1 alone could be satisfied by a mapping row for a label nothing detects; gate 2
    // alone could be satisfied by witnesses that skip a corpus folder. Together they can't.

    /// req_h1: every domain in the shipped corpus must be in the union `domains_for_stack` can
    /// emit (plus the two the proposal pipeline selects without it — see
    /// `PIPELINE_SELECTED_DOMAINS`).
    ///
    /// FAILS BEFORE THE FIX: on unmodified HEAD this reported 16 orphaned domains covering 94
    /// rules — `concurrency` (1), `csharp:aspnetcore` (8), `csharp:efcore` (7), `go:gorm` (5),
    /// `go:grpc` (5), `go:web` (5), `integration` (3), `java:spring` (9),
    /// `javascript:angular` (11), `javascript:nest` (5), `javascript:vue` (6), `process` (4),
    /// `ruby:rails` (10), `rust:axum` (6), `rust:sqlx` (4), `rust:tokio` (5). Verified by
    /// enumerating `crates/rules/principles/**` against the pre-change match arms.
    #[tokio::test]
    async fn req_h1_every_corpus_domain_is_emittable_by_some_stack() {
        let Some(corpus) = corpus_domains().await else {
            return;
        };
        let emittable = emittable_domains();
        let orphaned: Vec<&str> = corpus
            .iter()
            .map(String::as_str)
            .filter(|d| !emittable.contains(d))
            .collect();
        assert!(
            orphaned.is_empty(),
            "H1: these corpus domains can never be emitted for ANY stack, so every rule in \
             them is permanently unrunnable: {orphaned:?}\nemittable: {emittable:?}"
        );
    }

    /// One synthetic repo per corpus domain, proving that domain is reachable END TO END
    /// through the production pipeline. Deliberately generic: every witness is a manifest
    /// marker or file extension that identifies the language/framework in general (an
    /// `@angular/core` dependency, a `gorm.io/gorm` require line), never a path, table name or
    /// string lifted from any fixture or benchmark repo.
    ///
    /// `universal` and `agentic` are absent on purpose — `propose_corpus_rules` selects those
    /// without consulting `domains_for_stack` at all (see `PIPELINE_SELECTED_DOMAINS`), so
    /// they are covered by `req_a6_pipeline_selected_domains_bind_without_a_stack_match`.
    const DOMAIN_WITNESSES: &[(&str, &[(&str, &str)])] = &[
        // ── always-on: true of any repo whatever its stack ──────────────────────────────────
        ("testing", &[("README.md", "")]),
        ("process", &[("README.md", "")]),
        ("concurrency", &[("README.md", "")]),
        // ── JavaScript / TypeScript ─────────────────────────────────────────────────────────
        ("javascript", &[("src/app.js", "")]),
        ("javascript:typescript", &[("src/app.ts", "")]),
        ("javascript:testing", &[("src/app.ts", "")]),
        (
            "javascript:react",
            &[("src/app.jsx", ""), ("package.json", r#"{"dependencies":{"react":"18.2.0"}}"#)],
        ),
        (
            "javascript:next",
            &[("src/app.tsx", ""), ("package.json", r#"{"dependencies":{"next":"14.0.0"}}"#)],
        ),
        (
            "javascript:redux",
            &[("src/store.ts", ""), ("package.json", r#"{"dependencies":{"redux":"5.0.0"}}"#)],
        ),
        (
            "javascript:express",
            &[("src/server.js", ""), ("package.json", r#"{"dependencies":{"express":"4.19.0"}}"#)],
        ),
        (
            "javascript:nest",
            &[
                ("src/main.ts", ""),
                ("package.json", r#"{"dependencies":{"@nestjs/core":"10.0.0"}}"#),
            ],
        ),
        (
            "javascript:vue",
            &[("src/app.ts", ""), ("package.json", r#"{"dependencies":{"vue":"3.4.0"}}"#)],
        ),
        (
            "javascript:angular",
            &[
                ("src/main.ts", ""),
                ("package.json", r#"{"dependencies":{"@angular/core":"17.0.0"}}"#),
            ],
        ),
        ("fullstack", &[("src/app.js", "")]),
        ("api-layer", &[("src/app.js", "")]),
        ("permissions", &[("src/app.js", "")]),
        (
            "ui",
            &[("src/app.jsx", ""), ("package.json", r#"{"dependencies":{"react":"18.2.0"}}"#)],
        ),
        // ── Rust ────────────────────────────────────────────────────────────────────────────
        ("rust", &[("src/main.rs", "")]),
        ("rust:testing", &[("src/main.rs", "")]),
        (
            "rust:dioxus",
            &[("src/main.rs", ""), ("Cargo.toml", "[dependencies]\ndioxus = \"0.5\"\n")],
        ),
        (
            "rust:seaorm",
            &[("src/main.rs", ""), ("Cargo.toml", "[dependencies]\nsea-orm = \"1.0\"\n")],
        ),
        (
            "rust:sqlx",
            &[("src/main.rs", ""), ("Cargo.toml", "[dependencies]\nsqlx = \"0.8\"\n")],
        ),
        (
            "rust:axum",
            &[("src/main.rs", ""), ("Cargo.toml", "[dependencies]\naxum = \"0.7\"\n")],
        ),
        (
            "rust:tokio",
            &[("src/main.rs", ""), ("Cargo.toml", "[dependencies]\ntokio = \"1\"\n")],
        ),
        // ── Python ──────────────────────────────────────────────────────────────────────────
        ("python", &[("app.py", "")]),
        ("python:testing", &[("app.py", "")]),
        ("python:fastapi", &[("app.py", ""), ("requirements.txt", "fastapi==0.110.0\n")]),
        ("python:django", &[("app.py", ""), ("requirements.txt", "django==5.0\n")]),
        ("python:flask", &[("app.py", ""), ("requirements.txt", "flask==3.0\n")]),
        // ── Go ──────────────────────────────────────────────────────────────────────────────
        ("go", &[("main.go", "")]),
        ("go:testing", &[("main.go", "")]),
        (
            "go:web",
            &[
                ("main.go", ""),
                ("go.mod", "module example\n\nrequire github.com/gin-gonic/gin v1.9.1\n"),
            ],
        ),
        (
            "go:gorm",
            &[("main.go", ""), ("go.mod", "module example\n\nrequire gorm.io/gorm v1.25.0\n")],
        ),
        (
            "go:grpc",
            &[
                ("main.go", ""),
                ("go.mod", "module example\n\nrequire google.golang.org/grpc v1.62.0\n"),
            ],
        ),
        // ── JVM ─────────────────────────────────────────────────────────────────────────────
        ("java", &[("src/Main.java", "")]),
        ("java:testing", &[("src/Main.java", "")]),
        (
            "java:spring",
            &[
                ("src/Main.java", ""),
                (
                    "pom.xml",
                    "<dependency><groupId>org.springframework.boot</groupId>\
                     <artifactId>spring-boot-starter-web</artifactId></dependency>",
                ),
            ],
        ),
        // ── .NET ────────────────────────────────────────────────────────────────────────────
        ("csharp", &[("Program.cs", "")]),
        ("csharp:testing", &[("Program.cs", "")]),
        (
            "csharp:aspnetcore",
            &[
                ("Program.cs", ""),
                ("App.csproj", "<PackageReference Include=\"Microsoft.AspNetCore.App\" />"),
            ],
        ),
        (
            "csharp:efcore",
            &[
                ("Program.cs", ""),
                (
                    "App.csproj",
                    "<PackageReference Include=\"Microsoft.EntityFrameworkCore\" Version=\"8.0.0\" />",
                ),
            ],
        ),
        // ── Ruby ────────────────────────────────────────────────────────────────────────────
        ("ruby", &[("app.rb", "")]),
        ("ruby:testing", &[("app.rb", "")]),
        ("ruby:rails", &[("app.rb", ""), ("Gemfile", "gem \"rails\", \"~> 7.1\"\n")]),
        // ── Data / infra / CI ───────────────────────────────────────────────────────────────
        ("sql", &[("db/schema.sql", "create table t (id int);")]),
        ("ci-cd", &[(".github/workflows/ci.yml", "on: push\n")]),
        ("iac", &[("main.tf", "resource \"null_resource\" \"a\" {}\n")]),
        ("iac:terraform", &[("main.tf", "resource \"null_resource\" \"a\" {}\n")]),
        // ── Supabase: the CLI project config alone is a sufficient structural marker ─────────
        // (There is no bare `supabase` row: no rule lives directly in
        // `crates/rules/principles/supabase/`, so it is not a corpus domain —
        // `req_a6_no_witness_names_a_domain_the_corpus_does_not_have` caught exactly that.)
        ("supabase:rls", &[("supabase/config.toml", "project_id = \"example\"\n")]),
        ("supabase:auth", &[("supabase/config.toml", "project_id = \"example\"\n")]),
        ("supabase:secrets", &[("supabase/config.toml", "project_id = \"example\"\n")]),
        ("supabase:storage", &[("supabase/config.toml", "project_id = \"example\"\n")]),
        (
            "supabase:database-functions",
            &[("supabase/config.toml", "project_id = \"example\"\n")],
        ),
        ("supabase:exposure", &[("supabase/config.toml", "project_id = \"example\"\n")]),
        ("supabase:realtime", &[("supabase/config.toml", "project_id = \"example\"\n")]),
        // ── Firebase: the project config alone is a sufficient structural marker ─────────────
        (
            "firebase",
            &[("firebase.json", r#"{"firestore":{"rules":"firestore.rules"}}"#)],
        ),
        // ── AI: a model SDK in a dependency file ────────────────────────────────────────────
        (
            "ai-app",
            &[("package.json", r#"{"dependencies":{"openai":"4.0.0"}}"#)],
        ),
    ];

    /// req_a6: every corpus domain has a witness repo in [`DOMAIN_WITNESSES`], AND that witness
    /// really does produce the domain through the PRODUCTION pipeline (`detect_stack` →
    /// `domains_for_stack`) — not through the mapping table read directly.
    ///
    /// FAILS BEFORE THE FIX: the 16 orphaned domains listed on
    /// `req_h1_every_corpus_domain_is_emittable_by_some_stack` had no witness that could
    /// produce them, and for 7 of them (`javascript:nest`, `rust:tokio`, `java:spring`,
    /// `csharp:efcore`, `go:web`, `go:gorm`, `go:grpc`) `detect_frameworks` had no marker at
    /// all, so no witness COULD have been written without also adding detection.
    #[tokio::test]
    async fn req_a6_every_corpus_domain_has_a_detectable_witness_repo() {
        let Some(corpus) = corpus_domains().await else {
            return;
        };
        let mut missing_witness: Vec<&str> = Vec::new();
        let mut not_emitted: Vec<String> = Vec::new();
        for domain in corpus.iter().map(String::as_str) {
            if PIPELINE_SELECTED_DOMAINS.contains(&domain) {
                continue;
            }
            let Some((_, witness)) = DOMAIN_WITNESSES.iter().find(|(d, _)| *d == domain) else {
                missing_witness.push(domain);
                continue;
            };
            let repo_files = files(witness);
            let stack = detect_stack(&format!("witness/{domain}"), &repo_files);
            let emitted = domains_for_stack(&stack);
            if !emitted.iter().any(|d| d == domain) {
                not_emitted.push(format!(
                    "{domain}: witness detected as {stack:?} which emitted {emitted:?}"
                ));
            }
        }
        assert!(
            missing_witness.is_empty(),
            "A6: these corpus domains have no witness repo proving any real repo can reach \
             them — add detection + a witness, or the rules in them can never arm: \
             {missing_witness:?}"
        );
        assert!(
            not_emitted.is_empty(),
            "A6: these witnesses did NOT produce their domain through detect_stack -> \
             domains_for_stack: {not_emitted:#?}"
        );
    }

    /// req_a6 (anti-rot): no witness in [`DOMAIN_WITNESSES`] names a domain the corpus no
    /// longer has. Without this the witness table silently accumulates entries for deleted
    /// folders and stops being a readable statement of what the corpus covers.
    #[tokio::test]
    async fn req_a6_no_witness_names_a_domain_the_corpus_does_not_have() {
        let Some(corpus) = corpus_domains().await else {
            return;
        };
        let stale: Vec<&str> = DOMAIN_WITNESSES
            .iter()
            .map(|(d, _)| *d)
            .filter(|d| !corpus.contains(*d) && !DOMAINS_AWAITING_FIRST_RULE.contains(d))
            .collect();
        assert!(
            stale.is_empty(),
            "witnesses for domains not in the corpus: {stale:?}"
        );
    }

    /// The exemption in [`DOMAINS_AWAITING_FIRST_RULE`] ends with the first rule: once the corpus
    /// has the folder, the domain is held to the ordinary witness gates and must leave the list.
    #[tokio::test]
    async fn req_a6_a_domain_awaiting_its_first_rule_is_removed_from_the_exemption_once_it_has_one()
    {
        let Some(corpus) = corpus_domains().await else {
            return;
        };
        let landed: Vec<&str> = DOMAINS_AWAITING_FIRST_RULE
            .iter()
            .copied()
            .filter(|d| corpus.contains(*d))
            .collect();
        assert!(
            landed.is_empty(),
            "these domains now have corpus rules: delete them from DOMAINS_AWAITING_FIRST_RULE: \
             {landed:?}"
        );
    }

    /// The corpus gate cannot check a domain it does not have yet, so the witness of every domain
    /// in [`DOMAINS_AWAITING_FIRST_RULE`] is proved here instead, through the production pipeline.
    #[test]
    fn req_a6_a_domain_awaiting_its_first_rule_still_has_a_working_witness() {
        for domain in DOMAINS_AWAITING_FIRST_RULE {
            let (_, witness) = DOMAIN_WITNESSES
                .iter()
                .find(|(d, _)| d == domain)
                .unwrap_or_else(|| panic!("{domain} has no witness"));
            let stack = detect_stack(&format!("witness/{domain}"), &files(witness));
            let emitted = domains_for_stack(&stack);
            assert!(
                emitted.iter().any(|d| d == domain),
                "{domain}: witness detected as {stack:?} which emitted {emitted:?}"
            );
        }
    }

    /// One manifest file per framework label [`FRAMEWORK_DOMAINS`] maps: `(label, path,
    /// content)`. A mapping row keyed on a label `detect_frameworks` can never produce would
    /// make `emittable_domains` claim reachability the pipeline does not have — the subtler
    /// half of A6, and the reason gate 1 alone is not enough.
    const FRAMEWORK_WITNESSES: &[(&str, &str, &str)] = &[
        ("Dioxus", "Cargo.toml", "[dependencies]\ndioxus = \"0.5\"\n"),
        ("Leptos", "Cargo.toml", "[dependencies]\nleptos = \"0.6\"\n"),
        ("Axum", "Cargo.toml", "[dependencies]\naxum = \"0.7\"\n"),
        ("Actix", "Cargo.toml", "[dependencies]\nactix-web = \"4\"\n"),
        ("Tokio", "Cargo.toml", "[dependencies]\ntokio = \"1\"\n"),
        (
            "SeaORM",
            "Cargo.toml",
            "[dependencies]\nsea-orm = \"1.0\"\n",
        ),
        ("sqlx", "Cargo.toml", "[dependencies]\nsqlx = \"0.8\"\n"),
        ("Diesel", "Cargo.toml", "[dependencies]\ndiesel = \"2\"\n"),
        (
            "Next.js",
            "package.json",
            r#"{"dependencies":{"next":"14.0.0"}}"#,
        ),
        (
            "React",
            "package.json",
            r#"{"dependencies":{"react":"18.2.0"}}"#,
        ),
        (
            "Redux",
            "package.json",
            r#"{"dependencies":{"redux":"5.0.0"}}"#,
        ),
        ("Vue", "package.json", r#"{"dependencies":{"vue":"3.4.0"}}"#),
        (
            "Angular",
            "package.json",
            r#"{"dependencies":{"@angular/core":"17.0.0"}}"#,
        ),
        (
            "Svelte",
            "package.json",
            r#"{"dependencies":{"svelte":"4.2.0"}}"#,
        ),
        (
            "Express",
            "package.json",
            r#"{"dependencies":{"express":"4.19.0"}}"#,
        ),
        (
            "NestJS",
            "package.json",
            r#"{"dependencies":{"@nestjs/core":"10.0.0"}}"#,
        ),
        ("FastAPI", "requirements.txt", "fastapi==0.110.0\n"),
        ("Django", "requirements.txt", "django==5.0\n"),
        ("Flask", "requirements.txt", "flask==3.0\n"),
        ("SQLAlchemy", "requirements.txt", "sqlalchemy==2.0.29\n"),
        ("Pydantic", "requirements.txt", "pydantic==2.6.0\n"),
        (
            "Gin",
            "go.mod",
            "module example\n\nrequire github.com/gin-gonic/gin v1.9.1\n",
        ),
        (
            "Echo",
            "go.mod",
            "module example\n\nrequire github.com/labstack/echo/v4 v4.11.0\n",
        ),
        (
            "Chi",
            "go.mod",
            "module example\n\nrequire github.com/go-chi/chi/v5 v5.0.12\n",
        ),
        (
            "Fiber",
            "go.mod",
            "module example\n\nrequire github.com/gofiber/fiber/v2 v2.52.0\n",
        ),
        (
            "Gorilla Mux",
            "go.mod",
            "module example\n\nrequire github.com/gorilla/mux v1.8.1\n",
        ),
        (
            "GORM",
            "go.mod",
            "module example\n\nrequire gorm.io/gorm v1.25.0\n",
        ),
        (
            "gRPC-Go",
            "go.mod",
            "module example\n\nrequire google.golang.org/grpc v1.62.0\n",
        ),
        (
            "Spring",
            "pom.xml",
            "<dependency><groupId>org.springframework.boot</groupId></dependency>",
        ),
        (
            "ASP.NET",
            "App.csproj",
            "<PackageReference Include=\"Microsoft.AspNetCore.App\" />",
        ),
        (
            "Entity Framework Core",
            "App.csproj",
            "<PackageReference Include=\"Microsoft.EntityFrameworkCore\" Version=\"8.0.0\" />",
        ),
        ("Rails", "Gemfile", "gem \"rails\", \"~> 7.1\"\n"),
        (
            "Supabase",
            "supabase/config.toml",
            "project_id = \"example\"\n",
        ),
        (
            "Terraform",
            "main.tf",
            "resource \"null_resource\" \"a\" {}\n",
        ),
        (
            "Terragrunt",
            "terragrunt.hcl",
            "terraform { source = \".\" }\n",
        ),
        (
            "Firebase",
            "firebase.json",
            r#"{"firestore":{"rules":"firestore.rules"}}"#,
        ),
        ("Bicep", "main.bicep", "param location string\n"),
        ("Pulumi", "Pulumi.yaml", "name: example\nruntime: nodejs\n"),
        (
            "CloudFormation",
            "template.yaml",
            "AWSTemplateFormatVersion: '2010-09-09'\nResources: {}\n",
        ),
        ("GitHub Actions", ".github/workflows/ci.yml", "on: push\n"),
        ("GitLab CI", ".gitlab-ci.yml", "stages: [build]\n"),
        ("CircleCI", ".circleci/config.yml", "version: 2.1\n"),
        (
            "Azure Pipelines",
            "azure-pipelines.yml",
            "trigger: [main]\n",
        ),
        ("Travis CI", ".travis.yml", "language: node_js\n"),
        (
            "Bitbucket Pipelines",
            "bitbucket-pipelines.yml",
            "pipelines: {}\n",
        ),
        ("Drone CI", ".drone.yml", "kind: pipeline\n"),
        ("Jenkins", "Jenkinsfile", "pipeline { agent any }\n"),
        ("Gitea Actions", ".gitea/workflows/test.yml", "on: push\n"),
        (
            "Forgejo Actions",
            ".forgejo/workflows/test.yml",
            "on: push\n",
        ),
        ("Buildkite", ".buildkite/pipeline.yml", "steps: []\n"),
        ("Woodpecker CI", ".woodpecker.yml", "steps: []\n"),
        ("AWS CDK", "cdk.json", "{ \"app\": \"node bin/app.js\" }"),
        (
            "Kubernetes",
            "deploy/web.yaml",
            "apiVersion: apps/v1\nkind: Deployment\n",
        ),
        ("Docker Compose", "compose.yaml", "services: {}\n"),
        ("Hosting settings", "fly.toml", "app = \"orders\"\n"),
        ("AI agent settings", ".mcp.json", "{ \"mcpServers\": {} }"),
        (
            "AI app",
            "package.json",
            r#"{"dependencies":{"openai":"4.0.0"}}"#,
        ),
        (
            "Prisma",
            "prisma/schema.prisma",
            "datasource db {\n  provider = \"sqlite\"\n}\n",
        ),
        (
            "Prisma on MongoDB",
            "prisma/schema.prisma",
            "datasource db {\n  provider = \"mongodb\"\n}\n",
        ),
        (
            "Drizzle",
            "package.json",
            r#"{"dependencies":{"drizzle-orm":"0.45.0"}}"#,
        ),
        (
            "TypeORM",
            "package.json",
            r#"{"dependencies":{"typeorm":"0.3.0"}}"#,
        ),
        (
            "Sequelize",
            "package.json",
            r#"{"dependencies":{"sequelize":"6.0.0"}}"#,
        ),
        (
            "Knex",
            "package.json",
            r#"{"dependencies":{"knex":"3.0.0"}}"#,
        ),
        (
            "Kysely",
            "package.json",
            r#"{"dependencies":{"kysely":"0.28.0"}}"#,
        ),
        (
            "MikroORM",
            "package.json",
            r#"{"dependencies":{"@mikro-orm/mysql":"6.0.0"}}"#,
        ),
        (
            "MikroORM on MongoDB",
            "package.json",
            r#"{"dependencies":{"@mikro-orm/mongodb":"6.0.0"}}"#,
        ),
        (
            "Mongoose",
            "package.json",
            r#"{"dependencies":{"mongoose":"8.0.0"}}"#,
        ),
        (
            "MongoDB driver",
            "package.json",
            r#"{"dependencies":{"mongodb":"7.0.0"}}"#,
        ),
        (
            "node-postgres",
            "package.json",
            r#"{"dependencies":{"pg":"8.0.0"}}"#,
        ),
        (
            "Postgres.js",
            "package.json",
            r#"{"dependencies":{"postgres":"3.0.0"}}"#,
        ),
        (
            "mysql",
            "package.json",
            r#"{"dependencies":{"mysql":"2.18.1"}}"#,
        ),
        ("Firestore", "firestore.rules", "rules_version = '2';\n"),
        (
            "mysql2",
            "package.json",
            r#"{"dependencies":{"mysql2":"3.0.0"}}"#,
        ),
        (
            "better-sqlite3",
            "package.json",
            r#"{"dependencies":{"better-sqlite3":"12.0.0"}}"#,
        ),
        (
            "Neo4j driver",
            "package.json",
            r#"{"dependencies":{"neo4j-driver":"6.0.0"}}"#,
        ),
    ];

    /// req_a6: every framework label in the mapping table is producible by
    /// `detect_frameworks`, and every witness really produces its own label.
    ///
    /// FAILS BEFORE THE FIX: `NestJS`, `Tokio`, `Spring`, `Entity Framework Core`, `Gin`,
    /// `Echo`, `Chi`, `Fiber`, `Gorilla Mux`, `GORM` and `gRPC-Go` had no marker in
    /// `detect_frameworks` at all — `pom.xml`/`build.gradle` were not even matched as
    /// manifests, and `go.mod` only ever emitted the bare label "Go modules".
    #[test]
    fn req_a6_every_framework_label_in_the_mapping_table_is_detectable() {
        let missing_witness: Vec<&str> = mapped_framework_labels()
            .into_iter()
            .filter(|fw| !FRAMEWORK_WITNESSES.iter().any(|(label, _, _)| label == fw))
            .collect();
        assert!(
            missing_witness.is_empty(),
            "A6: FRAMEWORK_DOMAINS maps these labels but no witness proves detect_frameworks \
             can produce them: {missing_witness:?}"
        );
        let mut undetected: Vec<String> = Vec::new();
        for (label, path, content) in FRAMEWORK_WITNESSES {
            let mut out = std::collections::BTreeSet::new();
            detect_frameworks(path, content, &mut out);
            if !out.contains(*label) {
                undetected.push(format!("{label}: {path} detected {out:?}"));
            }
        }
        assert!(
            undetected.is_empty(),
            "A6: these witnesses did not produce their own framework label: {undetected:#?}"
        );
    }

    /// req_a6: `universal` and `agentic` rules bind WITHOUT any stack match, which is why they
    /// are excluded from the witness table. Proves the exclusion is real behaviour, not an
    /// unverified assumption that would let a genuinely orphaned domain hide behind it.
    #[tokio::test]
    async fn req_a6_pipeline_selected_domains_bind_without_a_stack_match() {
        let Some(corpus) = corpus_domains().await else {
            return;
        };
        // A repo whose stack maps to NONE of the pipeline-selected domains.
        let repo_files = files(&[("README.md", "# docs only")]);
        let stack = detect_stack("witness/pipeline-selected", &repo_files);
        let domains = domains_for_stack(&stack);
        for special in PIPELINE_SELECTED_DOMAINS {
            if !corpus.contains(*special) {
                continue;
            }
            assert!(
                !domains.iter().any(|d| d == special),
                "sanity: {special} must NOT come from domains_for_stack — if it does, it \
                 belongs in the witness table instead"
            );
        }
        let repo_domains = vec![("witness/pipeline-selected".to_string(), domains)];
        let proposed = propose_corpus_rules(&repo_domains).await;
        for special in PIPELINE_SELECTED_DOMAINS {
            if !corpus.contains(*special) {
                continue;
            }
            let bound: Vec<&ProposedRule> = proposed
                .iter()
                .filter(|r| &r.domain == special && !r.repos.is_empty())
                .collect();
            assert!(
                !bound.is_empty(),
                "{special} rules must bind to a repo with no matching stack domain — that is \
                 why they are exempt from the witness gate"
            );
        }
    }

    // ── targeted regression tests for the families A6 named ─────────────────────────────────

    /// req_a6: the exact shape the audit called out — a Nest + TypeScript API repo must arm the
    /// `javascript:nest` rules. Before the fix `detect_frameworks` had no `@nestjs/*` marker
    /// and `domains_for_stack` had no `javascript:nest` arm, so all 5 rules in that folder were
    /// unreachable for every repo that has ever been or will ever be scanned.
    #[tokio::test]
    async fn req_a6_a_nest_repo_arms_the_nest_rules() {
        let repo_files = files(&[
            ("src/main.ts", "import { NestFactory } from '@nestjs/core';"),
            (
                "package.json",
                r#"{"dependencies":{"@nestjs/core":"10.0.0"}}"#,
            ),
        ]);
        let stack = detect_stack("acme/api", &repo_files);
        assert!(
            stack.frameworks.contains(&"NestJS".to_string()),
            "{stack:?}"
        );
        let domains = domains_for_stack(&stack);
        assert!(
            domains.contains(&"javascript:nest".to_string()),
            "{domains:?}"
        );
        // The `javascript` baseline must come along via the child → parent expansion.
        assert!(domains.contains(&"javascript".to_string()), "{domains:?}");

        let repo_domains = vec![("acme/api".to_string(), domains)];
        let proposed = propose_corpus_rules(&repo_domains).await;
        let nest: Vec<&ProposedRule> = proposed
            .iter()
            .filter(|r| r.domain == "javascript:nest")
            .collect();
        assert!(
            !nest.is_empty(),
            "the corpus has javascript:nest rules to propose"
        );
        let unbound: Vec<&String> = nest
            .iter()
            .filter(|r| !r.repos.contains(&"acme/api".to_string()))
            .map(|r| &r.id)
            .collect();
        assert!(
            unbound.is_empty(),
            "every nest rule must bind to this repo: {unbound:?}"
        );
        let unarmed: Vec<&String> = nest
            .iter()
            .filter(|r| !r.is_auto_recommended)
            .map(|r| &r.id)
            .collect();
        assert!(
            unarmed.is_empty(),
            "every stack-matched, grounded nest rule must be pre-checked: {unarmed:?}"
        );
    }

    /// The eight Terraform rules live in `iac:terraform`: a Terraform repo proposes all of them
    /// plus the generic `ARCH-IAC-1`.
    #[tokio::test]
    async fn a_terraform_repo_proposes_the_eight_terraform_rules_and_arch_iac() {
        let repo_files = files(&[("main.tf", "resource \"null_resource\" \"a\" {}\n")]);
        let stack = detect_stack("acme/infra", &repo_files);
        let repo_domains = vec![("acme/infra".to_string(), domains_for_stack(&stack))];
        let proposed = propose_corpus_rules(&repo_domains).await;
        // The whole library is listed; only the stack-matched rules are recommended (selected).
        let ids: std::collections::BTreeSet<&str> = proposed
            .iter()
            .filter(|r| r.recommended)
            .map(|r| r.id.as_str())
            .collect();
        assert!(ids.contains("ARCH-IAC-1"), "ARCH-IAC-1 missing");
        for id in TERRAFORM_RULE_IDS {
            assert!(ids.contains(id), "{id} not proposed for a Terraform repo");
        }
    }

    /// A Bicep-only repo proposes `ARCH-IAC-1` and NONE of the Terraform rules, so the report's
    /// headline "rules checked" count (the audited set) never includes them.
    #[tokio::test]
    async fn a_bicep_only_repo_proposes_no_terraform_rules() {
        let repo_files = files(&[("infra/main.bicep", "param location string\n")]);
        let stack = detect_stack("acme/infra", &repo_files);
        let repo_domains = vec![("acme/infra".to_string(), domains_for_stack(&stack))];
        let proposed = propose_corpus_rules(&repo_domains).await;
        // The whole library is listed; only the stack-matched rules are recommended (selected).
        let ids: std::collections::BTreeSet<&str> = proposed
            .iter()
            .filter(|r| r.recommended)
            .map(|r| r.id.as_str())
            .collect();
        assert!(ids.contains("ARCH-IAC-1"), "ARCH-IAC-1 missing");
        for id in TERRAFORM_RULE_IDS {
            assert!(!ids.contains(id), "{id} must not be proposed for Bicep");
        }
    }

    const TERRAFORM_RULE_IDS: &[&str] = &[
        "IAC-TERRAFORM-ENCRYPTION-AT-REST-1",
        "IAC-TERRAFORM-DATABASE-EXPOSURE-1",
        "IAC-TERRAFORM-ACCESS-LOGGING-1",
        "IAC-TERRAFORM-DELETION-PROTECTION-1",
        "IAC-TERRAFORM-WILDCARD-IAM-POLICY-1",
        "IAC-TERRAFORM-PUBLIC-BUCKET-1",
        "IAC-TERRAFORM-REMOTE-STATE-1",
        "IAC-TERRAFORM-NETWORK-EXPOSURE-1",
    ];

    /// `ARCH-ONE-IMPORT-PATH-1` lives in the `javascript` domain, which a TypeScript repo
    /// reaches via `javascript:typescript` and a plain JavaScript repo reaches directly. No
    /// new wiring is needed; this proves it rather than assuming it. Also pins the negative:
    /// a Python-only repo must not be handed an ES-module re-export rule.
    #[tokio::test]
    async fn arch_one_import_path_is_proposed_for_typescript_and_javascript_stacks() {
        const ID: &str = "ARCH-ONE-IMPORT-PATH-1";
        for (repo, path) in [("acme/ts-app", "src/app.ts"), ("acme/js-app", "src/app.js")] {
            let repo_files = files(&[(path, "export const a = 1;")]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            assert!(
                domains.contains(&"javascript".to_string()),
                "{repo}: {domains:?}"
            );
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "javascript");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a policy rule is still auto-recommended (pre-checked)"
            );
            assert_eq!(rule.repos, vec![repo.to_string()]);
        }

        let py_files = files(&[("app/main.py", "print('hi')")]);
        let stack = detect_stack("acme/py-app", &py_files);
        let domains = domains_for_stack(&stack);
        let proposed = propose_corpus_rules(&[("acme/py-app".to_string(), domains)]).await;
        let rule = proposed.iter().find(|r| r.id == ID);
        assert!(
            rule.is_none_or(|r| !r.recommended),
            "a Python-only repo must not have {ID} suggested: {rule:?}"
        );
    }

    /// The thirteen Firebase rules (item 24) live in one `firebase` domain, which only a repo with
    /// a Firebase marker reaches: `firebase.json`, a rules file, a Firebase dependency or a
    /// FlutterFire package. A Node API, a Vue app and a Python repo get none of them.
    #[tokio::test]
    async fn firebase_rules_are_proposed_for_a_firebase_repo_and_not_for_a_plain_node_api() {
        const IDS: [&str; 13] = [
            "FIREBASE-RULES-OPEN-1",
            "FIREBASE-RULES-TEST-MODE-1",
            "FIREBASE-RULES-AUTH-ONLY-1",
            "FIREBASE-RULES-OWNERSHIP-1",
            "FIREBASE-RULES-FIELD-VALIDATION-1",
            "FIREBASE-RULES-RECURSIVE-WILDCARD-1",
            "FIREBASE-STORAGE-RULES-OPEN-1",
            "FIREBASE-RTDB-RULES-OPEN-1",
            "FIREBASE-ADMIN-CLAIMS-1",
            "FIREBASE-FUNCTIONS-AUTH-1",
            "FIREBASE-ADMIN-SDK-CLIENT-1",
            "FIREBASE-APP-CHECK-1",
            "FIREBASE-RULES-TESTS-1",
        ];
        let Some(corpus) = corpus_domains().await else {
            return;
        };
        if !corpus.contains("firebase") {
            return;
        }
        for (repo, pairs) in [
            (
                "acme/web",
                vec![("firebase.json", "{}"), ("src/index.ts", "export {};")],
            ),
            (
                "acme/flutter",
                vec![
                    ("pubspec.yaml", "dependencies:\n  firebase_core: ^3.0.0\n"),
                    ("lib/main.dart", "void main() {}"),
                ],
            ),
        ] {
            let repo_files = files(&pairs);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            for id in IDS {
                let rule = proposed
                    .iter()
                    .find(|r| r.id == id)
                    .unwrap_or_else(|| panic!("{id} must be proposed for {repo}"));
                assert_eq!(rule.domain, "firebase", "{id}");
                assert!(
                    rule.recommended,
                    "{repo}: {id} is suggested, not merely available"
                );
                assert_eq!(rule.repos, vec![repo.to_string()], "{id}");
            }
        }

        for (repo, pairs) in [
            (
                "acme/node-api",
                vec![
                    ("package.json", r#"{"dependencies":{"express":"4"}}"#),
                    ("src/index.ts", "export {};"),
                ],
            ),
            (
                "acme/vue-app",
                vec![
                    ("package.json", r#"{"dependencies":{"vue":"3"}}"#),
                    ("src/main.ts", "export {};"),
                ],
            ),
            ("acme/py-app", vec![("app/main.py", "print('hi')")]),
        ] {
            let repo_files = files(&pairs);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            for id in IDS {
                let rule = proposed.iter().find(|r| r.id == id);
                assert!(
                    rule.is_none_or(|r| !r.recommended),
                    "{repo}: {id} must not be suggested for a repo with no Firebase marker"
                );
            }
        }
    }

    /// `UI-REACT-HOOKS-LINT-1` lives in `javascript:react`, which the `React` framework label
    /// reaches (a `react` dependency in a manifest), so no `domains_for_stack` edit is needed.
    /// This proves it for React on JavaScript, on TypeScript and under Next.js, and proves the
    /// rule is NOT suggested for a Node API, a Vue app or a Python repo. It is proposed beside
    /// the two rules that own the lint violations themselves, never instead of them.
    #[tokio::test]
    async fn ui_react_hooks_lint_is_proposed_for_react_stacks_and_not_for_others() {
        const ID: &str = "UI-REACT-HOOKS-LINT-1";
        const OWNERS: [&str; 2] = [
            "JAVASCRIPT-REACT-RULES-OF-HOOKS-1",
            "JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1",
        ];
        for (repo, source, manifest) in [
            (
                "acme/react-js",
                "src/App.jsx",
                r#"{"dependencies":{"react":"18.2.0","react-dom":"18.2.0"}}"#,
            ),
            (
                "acme/react-ts",
                "src/App.tsx",
                r#"{"dependencies":{"react":"18.2.0"},"devDependencies":{"typescript":"5.4.0"}}"#,
            ),
            (
                "acme/next-app",
                "app/page.tsx",
                r#"{"dependencies":{"next":"14.0.0","react":"18.2.0"}}"#,
            ),
        ] {
            let repo_files = files(&[(source, "export {};"), ("package.json", manifest)]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            assert!(
                domains.contains(&"javascript:react".to_string()),
                "{repo}: {domains:?}"
            );
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "javascript:react");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a grounded rule is auto-recommended (pre-checked)"
            );
            assert_eq!(rule.repos, vec![repo.to_string()]);
            for owner in OWNERS {
                assert!(
                    proposed.iter().any(|r| r.id == owner && r.recommended),
                    "{repo}: {owner} owns the lint violations and must be proposed beside {ID}"
                );
            }
        }

        for (repo, source, manifest) in [
            (
                "acme/node-api",
                "src/server.js",
                Some(r#"{"dependencies":{"express":"4.19.0"}}"#),
            ),
            (
                "acme/vue-app",
                "src/main.ts",
                Some(r#"{"dependencies":{"vue":"3.4.0"}}"#),
            ),
            ("acme/py-app", "app/main.py", None),
        ] {
            let mut pairs = vec![(source, "export {};")];
            if let Some(manifest) = manifest {
                pairs.push(("package.json", manifest));
            }
            let repo_files = files(&pairs);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed.iter().find(|r| r.id == ID);
            assert!(
                rule.is_none_or(|r| !r.recommended),
                "{repo}: a repo that is not a React repo must not have {ID} suggested: {rule:?}"
            );
        }
    }

    /// `ARCH-SHARED-CONSTANT-1` lives in the `universal` domain, which `propose_corpus_rules`
    /// binds to every repo by id with no stack match. The literal extractor covers TypeScript,
    /// JavaScript, Python and Rust, so each of those stacks must be handed the rule, pre-checked
    /// (a policy rule is auto-recommended).
    #[tokio::test]
    async fn arch_shared_constant_is_proposed_for_typescript_python_and_rust_stacks() {
        const ID: &str = "ARCH-SHARED-CONSTANT-1";
        for (repo, path) in [
            ("acme/ts-app", "src/app.ts"),
            ("acme/js-app", "src/app.js"),
            ("acme/py-app", "app/main.py"),
            ("acme/rs-app", "src/main.rs"),
        ] {
            let repo_files = files(&[(path, "x")]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "universal");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a policy rule is still auto-recommended (pre-checked)"
            );
            assert_eq!(rule.repos, vec![repo.to_string()]);
        }
    }

    /// `ARCH-DEAD-CODE-1` lives in the `universal` domain, which is pipeline-selected and bound
    /// to every repo, so no stack wiring is needed; this proves it for the three languages the
    /// detector reads rather than assuming it. A `policy` rule is still auto-recommended.
    #[tokio::test]
    async fn arch_dead_code_is_proposed_for_typescript_python_and_rust_stacks() {
        const ID: &str = "ARCH-DEAD-CODE-1";
        for (repo, path, content) in [
            ("acme/ts-app", "src/app.ts", "export const a = 1;"),
            ("acme/py-app", "app/main.py", "print('hi')"),
            ("acme/rs-app", "src/lib.rs", "pub fn f() {}"),
        ] {
            let repo_files = files(&[(path, content)]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "universal");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a policy rule is still auto-recommended (pre-checked)"
            );
            assert_eq!(rule.repos, vec![repo.to_string()]);
        }
    }

    /// `ARCH-SINGLE-SOURCE-LOGIC-1` and `ARCH-NAMING-ONE-CONCEPT-1` (Wave C) live in the
    /// `universal` domain, bound to every repo by id with no stack match. The clone detector
    /// reads TypeScript, JavaScript, Python and Rust, so each of those stacks must be handed
    /// both rules, pre-checked (a policy rule is auto-recommended).
    #[tokio::test]
    async fn clone_logic_and_naming_rules_are_proposed_for_typescript_python_and_rust_stacks() {
        for id in ["ARCH-SINGLE-SOURCE-LOGIC-1", "ARCH-NAMING-ONE-CONCEPT-1"] {
            for (repo, path) in [
                ("acme/ts-app", "src/app.ts"),
                ("acme/js-app", "src/app.js"),
                ("acme/py-app", "app/main.py"),
                ("acme/rs-app", "src/main.rs"),
            ] {
                let repo_files = files(&[(path, "x")]);
                let stack = detect_stack(repo, &repo_files);
                let domains = domains_for_stack(&stack);
                let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
                let rule = proposed
                    .iter()
                    .find(|r| r.id == id)
                    .unwrap_or_else(|| panic!("{id} must be proposed for {repo}"));
                assert_eq!(rule.domain, "universal");
                assert!(
                    rule.recommended,
                    "{id} {repo}: suggested, not merely available"
                );
                assert!(
                    rule.is_auto_recommended,
                    "{id} {repo}: a policy rule is still auto-recommended (pre-checked)"
                );
                assert_eq!(rule.repos, vec![repo.to_string()]);
            }
        }
    }

    /// `UI-SHARED-PRIMITIVE-1` (Wave C) lives in the `ui` domain, which a React stack arms. The
    /// fixture is the `src/app.jsx` + React manifest every `ui` witness uses: a `.jsx` file in a
    /// React package must be handed the rule, pre-checked. A Python-only repo must not be.
    #[tokio::test]
    async fn ui_shared_primitive_is_proposed_for_a_react_jsx_stack_and_not_for_python() {
        const ID: &str = "UI-SHARED-PRIMITIVE-1";
        let repo = "acme/web";
        let repo_files = files(&[
            ("src/app.jsx", ""),
            ("package.json", r#"{"dependencies":{"react":"18.2.0"}}"#),
        ]);
        let stack = detect_stack(repo, &repo_files);
        let domains = domains_for_stack(&stack);
        assert!(domains.contains(&"ui".to_string()), "{domains:?}");
        let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
        let rule = proposed
            .iter()
            .find(|r| r.id == ID)
            .unwrap_or_else(|| panic!("{ID} must be proposed for a React stack"));
        assert_eq!(rule.domain, "ui");
        assert!(rule.recommended, "suggested, not merely available");
        assert!(rule.is_auto_recommended, "a policy rule is pre-checked");
        assert_eq!(rule.repos, vec![repo.to_string()]);

        let py_files = files(&[("app/main.py", "print('hi')")]);
        let stack = detect_stack("acme/py-app", &py_files);
        let domains = domains_for_stack(&stack);
        let proposed = propose_corpus_rules(&[("acme/py-app".to_string(), domains)]).await;
        let rule = proposed.iter().find(|r| r.id == ID);
        assert!(
            rule.is_none_or(|r| !r.recommended),
            "a Python-only repo must not have {ID} suggested: {rule:?}"
        );
    }

    /// `UI-STATE-SHAPE-1` (Wave D) lives in the `ui` domain, which a React stack arms, so no
    /// `domains_for_stack` edit is needed. Proved for React on JavaScript and on TypeScript (the
    /// checker reads `.jsx`, `.tsx`, `.js` and `.ts`); a Python-only repo is not handed it.
    #[tokio::test]
    async fn ui_state_shape_is_proposed_for_react_stacks_and_not_for_python() {
        const ID: &str = "UI-STATE-SHAPE-1";
        for (repo, source) in [
            ("acme/web-js", "src/app.jsx"),
            ("acme/web-ts", "src/App.tsx"),
        ] {
            let repo_files = files(&[
                (source, ""),
                ("package.json", r#"{"dependencies":{"react":"18.2.0"}}"#),
            ]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            assert!(domains.contains(&"ui".to_string()), "{repo}: {domains:?}");
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "ui");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a grounded rule is auto-recommended (pre-checked)"
            );
            assert_eq!(rule.repos, vec![repo.to_string()]);
        }

        let py_files = files(&[("app/main.py", "print('hi')")]);
        let stack = detect_stack("acme/py-app", &py_files);
        let domains = domains_for_stack(&stack);
        let proposed = propose_corpus_rules(&[("acme/py-app".to_string(), domains)]).await;
        let rule = proposed.iter().find(|r| r.id == ID);
        assert!(
            rule.is_none_or(|r| !r.recommended),
            "a Python-only repo must not have {ID} suggested: {rule:?}"
        );
    }

    /// `ARCH-BOUNDED-LIST-READS-1` lives in the `api-layer` domain, which every language stack
    /// arms (an unbounded list read is a backend fault in any language), so no
    /// `domains_for_stack` edit is needed. Proved for a Next.js app, a Django app and a Go service.
    #[tokio::test]
    async fn bounded_list_reads_is_proposed_for_js_python_and_go_backends() {
        const ID: &str = "ARCH-BOUNDED-LIST-READS-1";
        for (repo, path, manifest, manifest_body) in [
            (
                "acme/next-app",
                "app/api/orders/route.ts",
                "package.json",
                r#"{"dependencies":{"next":"15.0.0","react":"19.0.0"}}"#,
            ),
            (
                "acme/django-app",
                "orders/views.py",
                "requirements.txt",
                "django==5.1\n",
            ),
            (
                "acme/go-svc",
                "internal/http/orders.go",
                "go.mod",
                "module acme/svc\n",
            ),
        ] {
            let repo_files = files(&[(path, ""), (manifest, manifest_body)]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            assert!(
                domains.contains(&"api-layer".to_string()),
                "{repo}: {domains:?}"
            );
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "api-layer");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a grounded rule is auto-recommended (pre-checked)"
            );
            assert_eq!(rule.repos, vec![repo.to_string()]);
        }
    }

    /// #1642: slow work inside a request is a problem on every stack. Calls that wait in line are
    /// one where the language has a documented way to run them together: the parallel rule is
    /// suggested for JavaScript, Python, Go, C#, Rust, Java and Ruby and not for PHP, where its
    /// fix would not work. The rule on a query for each row is suggested wherever the parallel
    /// rule is, because that one hands such a loop over. On Rails the general slow work rule is
    /// not sent the Ruby files (`tests/applies_to_corpus.rs`).
    #[tokio::test]
    async fn the_waiting_rules_are_proposed_for_every_server_stack() {
        for (repo, path, manifest, manifest_body) in [
            (
                "acme/next-app",
                "app/api/orders/route.ts",
                "package.json",
                r#"{"dependencies":{"next":"15.0.0","react":"19.0.0"}}"#,
            ),
            (
                "acme/express-api",
                "server.js",
                "package.json",
                r#"{"dependencies":{"express":"4.19.0"}}"#,
            ),
            (
                "acme/fastapi-app",
                "app/main.py",
                "requirements.txt",
                "fastapi==0.115\n",
            ),
            (
                "acme/go-svc",
                "internal/http/orders.go",
                "go.mod",
                "module acme/svc\n",
            ),
            (
                "acme/rails-app",
                "app/controllers/orders_controller.rb",
                "Gemfile",
                "gem 'rails', '~> 8.0'\n",
            ),
            (
                "acme/laravel-app",
                "app/Http/Controllers/OrderController.php",
                "composer.json",
                "{}",
            ),
            (
                "acme/spring-app",
                "src/main/java/OrderController.java",
                "pom.xml",
                "<groupId>org.springframework.boot</groupId>",
            ),
            (
                "acme/dotnet-app",
                "Controllers/OrderController.cs",
                "Shop.csproj",
                "<PackageReference Include=\"Microsoft.AspNetCore.OpenApi\" />",
            ),
            (
                "acme/axum-svc",
                "src/routes/orders.rs",
                "Cargo.toml",
                "[dependencies]\naxum = \"0.8\"\n",
            ),
        ] {
            let repo_files = files(&[(path, ""), (manifest, manifest_body)]);
            let domains = domains_for_stack(&detect_stack(repo, &repo_files));
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            for id in [
                "ARCH-SLOW-WORK-OUT-OF-REQUEST-1",
                "ARCH-PARALLEL-INDEPENDENT-1",
                "SQL-DB-NPLUSONE-1",
            ] {
                let rule = proposed
                    .iter()
                    .find(|r| r.id == id)
                    .unwrap_or_else(|| panic!("{id} must be proposed for {repo}"));
                let offered = id != "ARCH-PARALLEL-INDEPENDENT-1" || repo != "acme/laravel-app";
                assert_eq!(rule.recommended, offered, "{repo}: {id} is suggested");
                assert_eq!(rule.is_auto_recommended, offered, "{repo}: {id}");
                assert_eq!(rule.repos, vec![repo.to_string()], "{id}");
            }
            let rails = proposed
                .iter()
                .find(|r| r.id == "RUBY-RAILS-BACKGROUND-JOBS-1")
                .expect("in the library");
            assert!(
                !rails.recommended,
                "{repo}: the general rule reports it in Rails too"
            );
        }
    }

    /// `JAVASCRIPT-REACT-EFFECT-CLEANUP-1` lives in the `javascript:react` domain, which any repo
    /// whose manifest depends on React arms (a Next.js app included), so no `domains_for_stack`
    /// edit is needed. A Python-only repo is not handed it.
    #[tokio::test]
    async fn react_effect_cleanup_is_proposed_for_react_and_next_stacks_and_not_for_python() {
        const ID: &str = "JAVASCRIPT-REACT-EFFECT-CLEANUP-1";
        for (repo, source, manifest) in [
            (
                "acme/web-js",
                "src/app.jsx",
                r#"{"dependencies":{"react":"18.2.0"}}"#,
            ),
            (
                "acme/web-ts",
                "src/App.tsx",
                r#"{"dependencies":{"react":"18.2.0"}}"#,
            ),
            (
                "acme/next-app",
                "app/page.tsx",
                r#"{"dependencies":{"next":"15.0.0","react":"19.0.0"}}"#,
            ),
        ] {
            let repo_files = files(&[(source, ""), ("package.json", manifest)]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            assert!(
                domains.contains(&"javascript:react".to_string()),
                "{repo}: {domains:?}"
            );
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "javascript:react");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a grounded rule is auto-recommended (pre-checked)"
            );
        }

        let py_files = files(&[("app/main.py", "print('hi')")]);
        let stack = detect_stack("acme/py-app", &py_files);
        let domains = domains_for_stack(&stack);
        let proposed = propose_corpus_rules(&[("acme/py-app".to_string(), domains)]).await;
        let rule = proposed.iter().find(|r| r.id == ID);
        assert!(
            rule.is_none_or(|r| !r.recommended),
            "a Python-only repo must not have {ID} suggested: {rule:?}"
        );
    }

    /// A JavaScript repository that does not depend on React (Vue, plain Node) is not proposed
    /// the React effect rule: it has no `useEffect`.
    #[tokio::test]
    async fn react_effect_cleanup_is_not_proposed_for_a_non_react_javascript_repo() {
        const ID: &str = "JAVASCRIPT-REACT-EFFECT-CLEANUP-1";
        for (repo, source, manifest) in [
            (
                "acme/vue-app",
                "src/main.js",
                r#"{"dependencies":{"vue":"3.4.0"}}"#,
            ),
            (
                "acme/node-api",
                "src/server.js",
                r#"{"dependencies":{"express":"4.19.0"}}"#,
            ),
        ] {
            let repo_files = files(&[(source, "export {};"), ("package.json", manifest)]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed.iter().find(|r| r.id == ID);
            assert!(
                rule.is_none_or(|r| !r.recommended),
                "{repo}: {ID} must not be suggested for a non-React repo: {rule:?}"
            );
        }
    }

    /// `JAVASCRIPT-ASYNC-REJECTION-HANDLED-1` lives in the `javascript` domain, which a
    /// JavaScript repo reaches directly and a TypeScript repo through the `javascript:typescript`
    /// parent expansion, so no `domains_for_stack` edit is needed. A Python repo is not handed it.
    #[tokio::test]
    async fn async_rejection_handled_is_proposed_for_js_and_ts_stacks_and_not_for_python() {
        const ID: &str = "JAVASCRIPT-ASYNC-REJECTION-HANDLED-1";
        for (repo, path) in [
            ("acme/js-app", "src/app.js"),
            ("acme/ts-app", "src/app.ts"),
            ("acme/tsx-app", "app/page.tsx"),
        ] {
            let repo_files = files(&[(path, "export {};")]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "javascript");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a grounded rule is auto-recommended (pre-checked)"
            );
        }

        let py_files = files(&[("app/main.py", "print('hi')")]);
        let stack = detect_stack("acme/py-app", &py_files);
        let domains = domains_for_stack(&stack);
        let proposed = propose_corpus_rules(&[("acme/py-app".to_string(), domains)]).await;
        let rule = proposed.iter().find(|r| r.id == ID);
        assert!(
            rule.is_none_or(|r| !r.recommended),
            "a Python-only repo must not have {ID} suggested: {rule:?}"
        );
    }

    /// `STYLE-NEEDLESS-COMPLEXITY-1` (Wave D) lives in the `javascript` domain, which a
    /// JavaScript repo reaches directly and a TypeScript repo through the `javascript:typescript`
    /// parent expansion, so no `domains_for_stack` edit is needed. A Python repo is not handed it.
    #[tokio::test]
    async fn style_needless_complexity_is_proposed_for_js_and_ts_stacks_and_not_for_python() {
        const ID: &str = "STYLE-NEEDLESS-COMPLEXITY-1";
        for (repo, path) in [
            ("acme/js-app", "src/app.js"),
            ("acme/ts-app", "src/app.ts"),
            ("acme/tsx-app", "src/App.tsx"),
        ] {
            let repo_files = files(&[(path, "export {};")]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "javascript");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a grounded rule is auto-recommended (pre-checked)"
            );
            assert_eq!(rule.repos, vec![repo.to_string()]);
        }

        let py_files = files(&[("app/main.py", "print('hi')")]);
        let stack = detect_stack("acme/py-app", &py_files);
        let domains = domains_for_stack(&stack);
        let proposed = propose_corpus_rules(&[("acme/py-app".to_string(), domains)]).await;
        let rule = proposed.iter().find(|r| r.id == ID);
        assert!(
            rule.is_none_or(|r| !r.recommended),
            "a Python-only repo must not have {ID} suggested: {rule:?}"
        );
    }

    /// `TESTING-MEANINGFUL-ASSERTION-1` (22e) lives in the `testing` domain, which is always on
    /// (`ALWAYS_ON_DOMAINS`), so no stack wiring is needed; this proves it for the three
    /// ecosystems the checker reads rather than assuming it.
    #[tokio::test]
    async fn testing_meaningful_assertion_is_proposed_for_js_python_and_rust_stacks() {
        const ID: &str = "TESTING-MEANINGFUL-ASSERTION-1";
        for (repo, path) in [
            ("acme/ts-app", "src/app.test.ts"),
            ("acme/py-app", "tests/test_app.py"),
            ("acme/rs-app", "src/lib.rs"),
        ] {
            let repo_files = files(&[(path, "x")]);
            let stack = detect_stack(repo, &repo_files);
            let domains = domains_for_stack(&stack);
            assert!(
                domains.contains(&"testing".to_string()),
                "{repo}: {domains:?}"
            );
            let proposed = propose_corpus_rules(&[(repo.to_string(), domains)]).await;
            let rule = proposed
                .iter()
                .find(|r| r.id == ID)
                .unwrap_or_else(|| panic!("{ID} must be proposed for {repo}"));
            assert_eq!(rule.domain, "testing");
            assert!(rule.recommended, "{repo}: suggested, not merely available");
            assert!(
                rule.is_auto_recommended,
                "{repo}: a grounded rule is auto-recommended (pre-checked)"
            );
            assert_eq!(rule.repos, vec![repo.to_string()]);
        }
    }

    /// req_a6: a plain Rust + Axum + Tokio + sqlx service must arm `rust:axum`, `rust:tokio`
    /// and `rust:sqlx` — the three Rust families the audit named, 15 rules between them.
    #[test]
    fn req_a6_a_rust_service_arms_axum_tokio_and_sqlx_domains() {
        let repo_files = files(&[
            ("src/main.rs", "fn main() {}"),
            (
                "Cargo.toml",
                "[dependencies]\naxum = \"0.7\"\ntokio = { version = \"1\" }\nsqlx = \"0.8\"\n",
            ),
        ]);
        let stack = detect_stack("acme/svc", &repo_files);
        let domains = domains_for_stack(&stack);
        for expected in [
            "rust",
            "rust:axum",
            "rust:tokio",
            "rust:sqlx",
            "sql",
            "api-layer",
        ] {
            assert!(
                domains.iter().any(|d| d == expected),
                "{expected} missing from {domains:?} (stack {stack:?})"
            );
        }
        // Still NOT SeaORM: a sqlx repo must not get entity-pattern rules (#52).
        assert!(!domains.iter().any(|d| d == "rust:seaorm"), "{domains:?}");
    }

    /// req_a6: `process` and `concurrency` are always-on. Their rules
    /// (`PROCESS-CONVENTIONAL-COMMIT-1`, `PROCESS-BRANCH-NAMING-1`,
    /// `PROCESS-COMMIT-DOC-1`, `PROCESS-ADO-LINK-1`, `PROC-PR-CONCURRENCY-1`) are about how
    /// commits/PRs are made, which is true of any repo — there is no stack that makes them
    /// irrelevant, so gating them on one was the defect.
    #[test]
    fn req_a6_process_and_concurrency_domains_are_emitted_for_any_repo() {
        for witness in [
            vec![("README.md", "")],
            vec![("src/main.rs", "fn main() {}")],
            vec![("app.py", "")],
        ] {
            let stack = detect_stack("acme/x", &files(&witness));
            let domains = domains_for_stack(&stack);
            for expected in ALWAYS_ON_DOMAINS {
                assert!(
                    domains.iter().any(|d| d == expected),
                    "{expected} must be emitted for {witness:?}: {domains:?}"
                );
            }
        }
    }

    /// The rules on whether the two sides of a call agree come with the API surface, whatever the
    /// number of repos, and a docs-only repo gets none of them (H1: "a rule that does not run
    /// because it is irrelevant to the scanned stack is CORRECT").
    #[tokio::test]
    async fn the_rules_on_both_sides_of_a_call_come_with_an_api_surface() {
        let ids = [
            "ARCH-APP-SERVER-AGREE-1",
            "ARCH-MESSAGE-BOTH-ENDS-1",
            "ARCH-SERVER-AUTHZ-1",
        ];
        let offered = |path: &'static str| async move {
            let stack = detect_stack("acme/app", &files(&[(path, "")]));
            propose_corpus_rules(&[("acme/app".to_string(), domains_for_stack(&stack))]).await
        };
        for path in ["src/server.js", "src/server.ts", "app/main.py"] {
            let rules = offered(path).await;
            for id in ids {
                let rule = rules
                    .iter()
                    .find(|r| r.id == id && r.recommended)
                    .unwrap_or_else(|| panic!("{id} must be offered for {path}"));
                assert!(rule.is_auto_recommended, "{id} must be on by default");
            }
        }
        // The whole library is always listed, so a rule can be switched on by hand: not suggested is
        // what "gets none of them" means.
        let docs = offered("README.md").await;
        for id in ids {
            assert!(
                !docs
                    .iter()
                    .any(|r| r.id == id && (r.recommended || r.is_auto_recommended)),
                "{id} has nothing to compare in a repo of documents"
            );
        }
    }

    /// Guards the no-false-positive direction of the new framework detectors: a plain
    /// TypeScript/React repo must not pick up Nest, Angular, Vue or any Go/JVM/.NET framework
    /// just because the detectors were widened.
    #[test]
    fn req_a6_widened_detection_does_not_misfire_on_an_unrelated_stack() {
        let repo_files = files(&[
            ("src/app.tsx", "export const App = () => null;"),
            (
                "package.json",
                r#"{"dependencies":{"react":"18.2.0","react-dom":"18.2.0"}}"#,
            ),
        ]);
        let stack = detect_stack("acme/web", &repo_files);
        let domains = domains_for_stack(&stack);
        for forbidden in [
            "javascript:nest",
            "javascript:angular",
            "javascript:vue",
            "go:web",
            "go:gorm",
            "go:grpc",
            "java:spring",
            "csharp:aspnetcore",
            "csharp:efcore",
            "ruby:rails",
            "rust:tokio",
            "rust:axum",
            "rust:sqlx",
            "ai-app",
        ] {
            assert!(
                !domains.iter().any(|d| d == forbidden),
                "{forbidden} must not be emitted for a plain React repo: {domains:?}"
            );
        }
    }
}
