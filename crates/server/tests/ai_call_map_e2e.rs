#![allow(clippy::unwrap_used)]
//! END-TO-END (#1132): every inspection builds the AI call map and saves it with the report, with
//! a statement of the file kinds the map does not read. A made-up repo per case, in a temp folder.
//! ZERO model calls: the AI review is off.

use std::collections::HashMap;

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
        true,
        None,
        camerata_server::llm::BackendResolution::Api,
        None,
        &HashMap::new(),
        camerata_server::cost_cap::RunControls::default(),
    )
    .await;
    report
}

#[tokio::test]
async fn an_inspection_of_an_app_with_a_model_call_lists_the_call_in_its_saved_map() {
    let dir = app(&[("package.json", OPENAI_PACKAGE), ("src/ask.ts", SDK_CALL)]);
    let report = inspect(dir.path()).await;
    // Through the saved shape: serialize and read back, as the saved inspection is.
    let saved: ScanReport = serde_json::from_value(serde_json::to_value(&report).unwrap()).unwrap();
    let Some(RepoAiMapState::Armed { map }) = saved.ai_call_map.repo("acme/shop") else {
        panic!("expected an armed map, got {:?}", saved.ai_call_map);
    };
    let sites = map.call_sites();
    assert_eq!(sites.len(), 1, "{sites:#?}");
    assert_eq!(sites[0].location().file.as_str(), "src/ask.ts");
    let coverage = map
        .coverage()
        .stated()
        .expect("the statement is saved with the map");
    assert!(
        coverage.not_read.iter().any(|k| k.kind == ".vue"),
        "{coverage:?}"
    );
}

#[tokio::test]
async fn an_app_whose_only_model_call_is_in_a_vue_file_gets_a_map_that_names_vue_as_not_read() {
    let vue = format!("<template><div/></template>\n<script>\n{SDK_CALL}</script>\n");
    let dir = app(&[("package.json", OPENAI_PACKAGE), ("src/Chat.vue", &vue)]);
    let report = inspect(dir.path()).await;
    let Some(RepoAiMapState::Armed { map }) = report.ai_call_map.repo("acme/shop") else {
        panic!("expected an armed map, got {:?}", report.ai_call_map);
    };
    assert!(map.call_sites().is_empty(), "the map does not read .vue");
    let coverage = map.coverage().stated().expect("stated");
    let vue_kind = coverage.not_read.iter().find(|k| k.kind == ".vue").unwrap();
    assert_eq!(vue_kind.files, 1);
    assert!(map.coverage().statement().contains(".vue"));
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
    let report = inspect(dir.path()).await;
    let Some(RepoAiMapState::Armed { map }) = report.ai_call_map.repo("acme/shop") else {
        panic!("expected an armed map, got {:?}", report.ai_call_map);
    };
    let coverage = map.coverage().stated().expect("stated");
    assert!(coverage.walk_skipped_files >= 1, "{coverage:?}");
    assert!(map.coverage().statement().contains("skipped"));
}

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
    assert!(
        matches!(report.ai_call_map, AiCallMap::Built { .. }),
        "{:?}",
        report.ai_call_map
    );
    assert_eq!(
        report.ai_call_map.repo("acme/shop"),
        Some(&RepoAiMapState::NotArmed)
    );
}

#[tokio::test]
async fn an_older_saved_inspection_loads_as_map_not_built() {
    let dir = app(&[("package.json", OPENAI_PACKAGE), ("src/ask.ts", SDK_CALL)]);
    let report = inspect(dir.path()).await;
    let mut saved = serde_json::to_value(&report).unwrap();
    assert!(saved.get("ai_call_map").is_some(), "the new field is saved");
    // The inspection as a build before #1132 saved it: no such key.
    saved.as_object_mut().unwrap().remove("ai_call_map");
    let older: ScanReport = serde_json::from_value(saved).unwrap();
    assert_eq!(older.ai_call_map, AiCallMap::NotBuilt);
    assert_eq!(older.ai_call_map.repo("acme/shop"), None);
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
    let Some(RepoAiMapState::Armed { map }) = report.ai_call_map.repo("acme/shop") else {
        panic!("expected an armed map, got {:?}", report.ai_call_map);
    };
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
