#![allow(clippy::unwrap_used)]
//! END-TO-END (#1132): every inspection of a repo with AI use builds the AI call map and saves it
//! with the report, with a statement of the file kinds the map does not read. A made-up repo
//! per case, in a temp folder. ZERO model calls: the AI review is off.

use std::collections::HashMap;

use camerata_checks::ai_app::inventory::AiInventory;
use camerata_server::ai_inventory::RepoAiMap;
use camerata_server::onboard::{AiCallMap, RepoAiMapState, ScanReport};

const SDK_CALL: &str = "import OpenAI from \"openai\";\nconst client = new OpenAI();\nexport async function ask(q) {\n  return client.chat.completions.create({ model: \"gpt-4o\", messages: [{ role: \"user\", content: q }] });\n}\n";
const OPENAI_PACKAGE: &str = "{\"name\":\"acme-shop\",\"dependencies\":{\"openai\":\"4.0.0\"}}\n";

fn write(root: &std::path::Path, rel: &str, content: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

fn app(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    for (rel, content) in files {
        write(dir.path(), rel, content);
    }
    dir
}

async fn inspect(dir: &std::path::Path) -> ScanReport {
    inspect_with(dir, true).await
}

/// The inspection, with its deterministic checks on or off.
async fn inspect_with(dir: &std::path::Path, deterministic: bool) -> ScanReport {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let sources = vec![("acme/shop".to_string(), dir.to_path_buf())];
    let (report, _manifest) = camerata_server::onboard::audit_repos_controlled(
        &camerata_server::credentials::MemoryCredentialStore::new(),
        &sources,
        &[],
        Vec::new(),
        None,
        None,
        camerata_server::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        true,
        false,
        deterministic,
        None,
        camerata_server::llm::BackendResolution::Api,
        None,
        &HashMap::new(),
        camerata_server::cost_cap::RunControls::default(),
    )
    .await;
    report
}

/// What the run recorded about the AI in the repo, through the saved shape: written and read
/// back, as the saved inspection is.
fn recorded(report: &ScanReport) -> Option<RepoAiMap> {
    let saved: ScanReport = serde_json::from_value(serde_json::to_value(report).unwrap()).unwrap();
    let maps = saved.ai_call_map.armed();
    assert!(maps.len() <= 1, "one map for one repo: {maps:#?}");
    maps.into_iter().next().cloned()
}

/// The saved map of the repo.
fn map(report: &ScanReport) -> AiInventory {
    recorded(report)
        .expect("the run records the repo's AI")
        .inventory()
        .expect("the map reads back")
}

/// How many files of `kind` the map says it did not read.
fn not_read(map: &AiInventory, kind: &str) -> Option<usize> {
    let coverage = map
        .coverage()
        .stated()
        .expect("the statement is saved with the map");
    let of_kind = coverage.not_read.iter().find(|k| k.kind == kind);
    of_kind.map(|k| k.files)
}

#[tokio::test]
async fn an_inspection_of_an_app_with_a_model_call_lists_the_call_in_its_saved_map() {
    let dir = app(&[("package.json", OPENAI_PACKAGE), ("src/ask.ts", SDK_CALL)]);
    let map = map(&inspect(dir.path()).await);
    let sites = map.call_sites();
    assert_eq!(sites.len(), 1, "{sites:#?}");
    assert_eq!(sites[0].location().file.as_str(), "src/ask.ts");
    assert_eq!(not_read(&map, ".vue"), Some(0));
}

/// The map calls no model, so an inspection with its deterministic checks off builds it too.
#[tokio::test]
async fn an_inspection_with_its_deterministic_checks_off_builds_the_map_too() {
    let dir = app(&[("package.json", OPENAI_PACKAGE), ("src/ask.ts", SDK_CALL)]);
    let map = map(&inspect_with(dir.path(), false).await);
    assert_eq!(map.call_sites().len(), 1);
}

#[tokio::test]
async fn an_app_whose_only_model_call_is_in_a_vue_file_gets_a_map_that_names_vue_as_not_read() {
    let vue = format!("<template><div/></template>\n<script>\n{SDK_CALL}</script>\n");
    let dir = app(&[("package.json", OPENAI_PACKAGE), ("src/Chat.vue", &vue)]);
    let map = map(&inspect(dir.path()).await);
    assert!(map.call_sites().is_empty(), "the map does not read .vue");
    assert_eq!(not_read(&map, ".vue"), Some(1));
    assert!(map.coverage().statement().contains(".vue (1 file)"));
}

/// A Go app: stack detection finds its AI library, the map holds no call, and the Go file is
/// named as not read (the cloud review of PR 1156, must-fix 1).
#[tokio::test]
async fn a_go_app_gets_a_map_that_names_go_as_not_read() {
    let dir = app(&[
        (
            "go.mod",
            "module acme\n\ngo 1.22\n\nrequire github.com/sashabaranov/go-openai v1.36.0\n",
        ),
        (
            "main.go",
            "package main\n\nfunc main() {\n\tclient.CreateChatCompletion(ctx, req)\n}\n",
        ),
    ]);
    let report = inspect(dir.path()).await;
    let map = map(&report);
    assert!(map.call_sites().is_empty(), "the map does not read Go");
    assert_eq!(not_read(&map, ".go"), Some(1));
    let said = map.coverage().statement();
    assert!(
        said.contains("reads JavaScript, TypeScript and Python only"),
        "{said}"
    );
    let gaps = recorded(&report).expect("recorded").gaps();
    assert!(gaps.iter().any(|g| g.contains(".go (1 file)")), "{gaps:?}");
}

/// A repo with no AI library whose only model call is a plain `fetch` to a provider's host: the
/// host alone arms the map, the call is on it and the same map still states the kinds of file it
/// did not read (#723 and #1132 together).
#[tokio::test]
async fn a_plain_fetch_is_on_the_map_beside_the_statement_of_what_was_not_read() {
    let dir = app(&[
        (
            "package.json",
            "{\"name\":\"acme-shop\",\"dependencies\":{}}\n",
        ),
        (
            "src/ask.ts",
            "export const ask = (q: string) =>\n  fetch(\"https://api.openai.com/v1/chat/completions\", {\n    method: \"POST\",\n    body: JSON.stringify({ model: \"acme-1\", messages: [{ role: \"user\", content: q }] }),\n  });\n",
        ),
        ("src/Chat.vue", "<template><div/></template>\n"),
        ("worker/main.go", "package main\n\nfunc main() {}\n"),
    ]);
    let report = inspect(dir.path()).await;
    let map = map(&report);
    let sites = map.call_sites();
    assert_eq!(sites.len(), 1, "{sites:#?}");
    assert_eq!(sites[0].location().file.as_str(), "src/ask.ts");
    assert_eq!(sites[0].library, "fetch");
    assert_eq!(
        sites[0].provider.value().map(String::as_str),
        Some("openai")
    );
    assert_eq!(sites[0].model.value(), Some("acme-1"));

    assert_eq!(not_read(&map, ".vue"), Some(1));
    assert_eq!(not_read(&map, ".go"), Some(1));
    let said = map.coverage().statement();
    assert!(
        said.contains(".vue (1 file)") && said.contains(".go (1 file)"),
        "{said}"
    );
    let gaps = recorded(&report).expect("recorded").gaps();
    assert!(
        gaps.iter()
            .any(|g| g.contains(".vue (1 file)") && g.contains(".go (1 file)")),
        "{gaps:?}"
    );
}

/// A Blazor app whose one model call is in a `.razor` file: the walk names the file and does not
/// hand it over, so the map counts it and the run says so (must-fix 2).
#[tokio::test]
async fn a_blazor_app_gets_a_map_that_counts_its_razor_file_as_left_out() {
    let dir = app(&[
        (
            "App.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk.Web\">\n  <ItemGroup>\n    <PackageReference Include=\"OpenAI\" Version=\"2.0.0\" />\n  </ItemGroup>\n</Project>\n",
        ),
        (
            "Pages/Chat.razor",
            "@page \"/chat\"\n@code {\n    async Task Ask() => await client.CompleteChatAsync(messages);\n}\n",
        ),
    ]);
    let report = inspect(dir.path()).await;
    let map = map(&report);
    assert!(map.call_sites().is_empty());
    let coverage = map.coverage().stated().expect("stated");
    assert_eq!(
        coverage.walk_skipped_files, 2,
        "the .razor and the .csproj file: {coverage:?}"
    );
    let gaps = recorded(&report).expect("recorded").gaps();
    assert!(
        gaps.iter()
            .any(|g| g.contains("2 files") && g.contains("not read for model calls")),
        "{gaps:?}"
    );
}

#[tokio::test]
async fn files_the_walk_skipped_are_counted_in_the_saved_statement() {
    // A file over the size limit is named by the walk and never handed to the map.
    let big = "x".repeat(1_100_000);
    let dir = app(&[
        ("package.json", OPENAI_PACKAGE),
        ("src/ask.ts", SDK_CALL),
        ("src/huge.ts", &big),
    ]);
    let map = map(&inspect(dir.path()).await);
    let coverage = map.coverage().stated().expect("stated");
    assert!(coverage.walk_skipped_files >= 1, "{coverage:?}");
    assert!(map.coverage().statement().contains("skipped"));
}

/// A repo with no AI use is saved as not armed, with no map. Its stack says the AI signals were looked for, which an
/// older run's does not, so the two never read the same.
#[tokio::test]
async fn an_app_with_no_ai_use_is_saved_as_not_armed_never_as_not_built() {
    let dir = app(&[
        (
            "package.json",
            "{\"name\":\"acme-docs\",\"dependencies\":{}}\n",
        ),
        ("src/index.ts", "export const x = 1;\n"),
    ]);
    let report = inspect(dir.path()).await;
    assert!(recorded(&report).is_none());
    assert!(
        matches!(report.ai_call_map, AiCallMap::Built { .. }),
        "{:?}",
        report.ai_call_map
    );
    assert!(matches!(
        report.ai_call_map.repo("acme/shop"),
        Some(RepoAiMapState::NotArmed { .. })
    ));
    assert!(!report.stacks[0].frameworks.iter().any(|f| f == "AI app"));
    assert!(!report.stacks[0].ai_signals_checked.is_empty());
}

/// An inspection saved before the map has none: its AI repo has no record, which the coverage
/// statement reads as "not built", never as "no model calls".
#[tokio::test]
async fn an_older_saved_inspection_loads_as_map_not_built() {
    let dir = app(&[("package.json", OPENAI_PACKAGE), ("src/ask.ts", SDK_CALL)]);
    let report = inspect(dir.path()).await;
    let mut saved = serde_json::to_value(&report).unwrap();
    let keys = saved.as_object_mut().unwrap();
    assert!(keys.remove("ai_call_map").is_some(), "the map is saved");
    let older: ScanReport = serde_json::from_value(saved).unwrap();
    assert_eq!(older.ai_call_map, AiCallMap::NotBuilt);
    assert_eq!(older.ai_call_map.repo("acme/shop"), None);
    assert!(older.stacks[0].frameworks.iter().any(|f| f == "AI app"));
}

/// An inspection saved in the first shape of the record (the map alone, #1132) loads, and says
/// that what its map could not read was not recorded.
#[tokio::test]
async fn a_map_saved_before_its_gaps_were_recorded_never_reads_as_the_whole_answer() {
    let dir = app(&[("package.json", OPENAI_PACKAGE), ("src/ask.ts", SDK_CALL)]);
    let report = inspect(dir.path()).await;
    let mut saved = serde_json::to_value(&report).unwrap();
    let repo = saved["ai_call_map"]["repos"][0].as_object_mut().unwrap();
    for key in ["unread", "incomplete", "call_lines"] {
        repo.remove(key);
    }
    let older: ScanReport = serde_json::from_value(saved).unwrap();
    let kept = recorded(&older).expect("the map is kept");
    assert_eq!(kept.inventory().unwrap().call_sites().len(), 1);
    let gaps = kept.gaps();
    assert!(
        gaps.iter()
            .any(|g| g.contains("may not be the whole answer")),
        "{gaps:?}"
    );
}

#[tokio::test]
async fn a_file_the_walk_names_as_not_inspected_is_counted_in_the_saved_statement() {
    // PR 1156 review: a Blazor page holds the only model call; the walk sets `.razor` aside.
    let dir = app(&[
        (
            "App.csproj",
            "<Project><ItemGroup><PackageReference Include=\"OpenAI\" Version=\"2.0.0\" /></ItemGroup></Project>\n",
        ),
        ("Program.cs", "var x = 1;\n"),
        ("Pages/Chat.razor", "@code { }\n"),
    ]);
    let report = inspect(dir.path()).await;
    let map = map(&report);
    assert!(map.call_sites().is_empty());
    let coverage = map.coverage().stated().expect("stated");
    // `App.csproj` and `Pages/Chat.razor`: both are types the inspection does not inspect.
    assert_eq!(coverage.walk_skipped_files, 2, "{coverage:?}");
    assert!(
        coverage
            .not_read
            .iter()
            .any(|k| k.kind == ".cs" && k.files == 1),
        "{coverage:?}"
    );
    let said = map.coverage().statement();
    assert!(
        said.contains("a type the inspection does not read"),
        "{said}"
    );
}
