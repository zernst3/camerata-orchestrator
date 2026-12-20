#![allow(clippy::unwrap_used)]
//! END-TO-END (#996 item 2): stack detection reads the manifests the inspection does not read and
//! the walk never inspects, the same way #862 reads `go.mod`: `.csproj`, `.sln` and `.fsproj`
//! (ASP.NET detection can only fire through them), then `Pipfile`, then `build.sbt`. Each names
//! its frameworks in the stack row through the real walk and `scan_repos`, no language is added,
//! and none is read, billed or counted. Every repo is a made-up fixture in a temp folder.

use std::path::Path;

use camerata_server::onboard::count::count_repo;
use camerata_server::onboard::scope::ScanScope;

const SPEC: &str = "acme/app";
const UNRECOGNIZED: &str = "File type not recognized";

const CSPROJ: &str = "<Project Sdk=\"Microsoft.NET.Sdk.Web\">\n  <ItemGroup>\n    <PackageReference Include=\"Microsoft.AspNetCore.OpenApi\" Version=\"8.0.0\" />\n    <PackageReference Include=\"Microsoft.EntityFrameworkCore\" Version=\"8.0.0\" />\n  </ItemGroup>\n</Project>\n";
const SLN: &str = "Microsoft Visual Studio Solution File, Format Version 12.00\nProject(\"{FAE04EC0-301F-11D3-BF4B-00C04F79EFBC}\") = \"Acme.Api\", \"src\\Acme.Api\\Acme.Api.csproj\", \"{11111111-2222-3333-4444-555555555555}\"\nEndProject\n";
const FSPROJ: &str = "<Project Sdk=\"Microsoft.NET.Sdk.Web\">\n  <ItemGroup>\n    <PackageReference Include=\"Microsoft.AspNetCore.Authentication.JwtBearer\" Version=\"8.0.0\" />\n  </ItemGroup>\n</Project>\n";
const PIPFILE: &str =
    "[packages]\ndjango = \"*\"\nsqlalchemy = \"*\"\n\n[requires]\npython_version = \"3.12\"\n";
const BUILD_SBT: &str = "name := \"acme-api\"\n\nlibraryDependencies += \"org.springframework.boot\" % \"spring-boot-starter-web\" % \"3.2.0\"\n";

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn git(dest: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .current_dir(dest)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A committed repo of `files`.
fn repo(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (rel, body) in files {
        write(root, rel, body);
    }
    git(root, &["init", "-q", "-b", "main"]);
    git(
        root,
        &["config", "user.email", "detection-e2e@example.test"],
    );
    git(root, &["config", "user.name", "Detection E2E"]);
    git(root, &["add", "-f", "."]);
    git(root, &["commit", "-q", "-m", "fixture"]);
    dir
}

/// The detected stack of the repo at `root`: its languages and its frameworks.
async fn stack(root: &Path) -> (Vec<String>, Vec<String>) {
    let report = camerata_server::onboard::scan_repos(
        &[(SPEC.to_string(), root.to_path_buf())],
        Vec::new(),
        &ScanScope::none(),
    )
    .await;
    let stack = report.stacks.into_iter().next().expect("one stack");
    (stack.languages, stack.frameworks)
}

/// The languages and frameworks the stack shows with `manifest` and without it: the manifest adds
/// frameworks only, never a language.
async fn added_by(manifest: (&str, &str), code: (&str, &str)) -> Vec<String> {
    let with = repo(&[manifest, code]);
    let without = repo(&[code]);
    let (languages, frameworks) = stack(with.path()).await;
    let (plain_languages, plain_frameworks) = stack(without.path()).await;
    assert_eq!(languages, plain_languages, "no language is added");
    frameworks
        .into_iter()
        .filter(|f| !plain_frameworks.contains(f))
        .collect()
}

#[tokio::test]
async fn a_csproj_shows_asp_net_and_entity_framework_core() {
    let added = added_by(
        ("src/Acme.Api/Acme.Api.csproj", CSPROJ),
        ("src/Acme.Api/Program.cs", "var app = 1;\n"),
    )
    .await;
    assert_eq!(added, [".NET", "ASP.NET", "Entity Framework Core"]);
}

#[tokio::test]
async fn a_sln_shows_dotnet() {
    let added = added_by(
        ("Acme.sln", SLN),
        ("src/Acme.Api/Program.cs", "var app = 1;\n"),
    )
    .await;
    assert_eq!(added, [".NET"]);
}

#[tokio::test]
async fn an_fsproj_shows_asp_net() {
    let added = added_by(
        ("src/Acme.Web/Acme.Web.fsproj", FSPROJ),
        ("src/Acme.Web/app.ts", "export const a = 1;\n"),
    )
    .await;
    assert_eq!(added, [".NET", "ASP.NET"]);
}

#[tokio::test]
async fn a_pipfile_shows_django_and_sqlalchemy() {
    let added = added_by(("Pipfile", PIPFILE), ("app/views.py", "x = 1\n")).await;
    assert_eq!(added, ["Django", "SQLAlchemy"]);
}

#[tokio::test]
async fn a_build_sbt_shows_spring() {
    let added = added_by(
        ("build.sbt", BUILD_SBT),
        (
            "src/main/java/com/acme/App.java",
            "package com.acme;\n\npublic class App {}\n",
        ),
    )
    .await;
    assert_eq!(added, ["Spring"]);
}

/// None of the manifests is read, billed or counted, and none is listed as a file type not
/// recognized: each keeps the listing it had.
#[test]
fn no_manifest_is_counted_or_listed_as_a_file_type_not_recognized() {
    let dir = repo(&[
        ("src/Acme.Api/Acme.Api.csproj", CSPROJ),
        ("Acme.sln", SLN),
        ("src/Acme.Web/Acme.Web.fsproj", FSPROJ),
        ("Pipfile", PIPFILE),
        ("build.sbt", BUILD_SBT),
        ("app/views.py", "x = 1\n"),
    ]);
    let count = count_repo(dir.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    assert_eq!(count.total_files, 1, "app/views.py alone");
    let listed: Vec<&str> = count
        .not_read
        .iter()
        .filter(|g| g.reason == UNRECOGNIZED)
        .flat_map(|g| g.files.iter().map(|f| f.path.as_str()))
        .collect();
    assert!(listed.is_empty(), "{listed:?}");
}
