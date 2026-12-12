//! The dependency files the inspection does not read reach AI detection in a real scan (#370,
//! option 2 of the reader question): each test writes a temp repo and runs the scan the
//! inspection setup runs (`onboard::scan_repos`: the real file reader, then stack detection), so
//! what is asserted is what the "Found in" line shows. A repo with no AI library must read,
//! count and detect exactly what it did before.

use crate::onboard::{AiSignal, AiSignalKind, RepoStack};

fn write_repo(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a temp repo");
    for (path, content) in files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }
    dir
}

/// The stack the inspection setup's scan detects for a temp repo holding these files.
fn scanned_stack(files: &[(&str, &str)]) -> RepoStack {
    let dir = write_repo(files);
    let sources = vec![("acme/app".to_string(), dir.path().to_path_buf())];
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let report = runtime.block_on(crate::onboard::scan_repos(
        &sources,
        Vec::new(),
        &crate::onboard::scope::ScanScope::none(),
    ));
    assert_eq!(report.stacks.len(), 1, "{:?}", report.message);
    report.stacks[0].clone()
}

fn dependency(file: &str, library: &str) -> AiSignal {
    AiSignal {
        file: file.to_string(),
        library: library.to_string(),
        kind: AiSignalKind::Dependency,
    }
}

/// One AI library in each dependency file type the inspection does not read.
const AI_MANIFESTS: &[(&str, &str, AiSignalKind, &str)] = &[
    (
        "Pipfile",
        "[packages]\nopenai = \"*\"\n",
        AiSignalKind::Dependency,
        "openai",
    ),
    (
        "go.mod",
        "module acme/app\n\ngo 1.22\n\nrequire github.com/sashabaranov/go-openai v1.20.0\n",
        AiSignalKind::Dependency,
        "github.com/sashabaranov/go-openai",
    ),
    (
        "Gemfile",
        "source \"https://rubygems.org\"\ngem \"ruby-openai\"\n",
        AiSignalKind::Dependency,
        "ruby-openai",
    ),
    (
        "src/Api/Api.csproj",
        "<Project><ItemGroup><PackageReference Include=\"OpenAI\" Version=\"2.0.0\" /></ItemGroup></Project>\n",
        AiSignalKind::Dependency,
        "OpenAI",
    ),
    (
        "src/Lib/Lib.fsproj",
        "<Project><ItemGroup><PackageReference Include=\"Anthropic.SDK\" Version=\"4.0.0\" /></ItemGroup></Project>\n",
        AiSignalKind::Dependency,
        "Anthropic.SDK",
    ),
    (
        "src/Legacy/Legacy.vbproj",
        "<Project><ItemGroup><PackageReference Include=\"Azure.AI.OpenAI\" Version=\"2.0.0\" /></ItemGroup></Project>\n",
        AiSignalKind::Dependency,
        "Azure.AI.OpenAI",
    ),
    (
        "Directory.Packages.props",
        "<Project><ItemGroup><PackageVersion Include=\"Microsoft.SemanticKernel\" Version=\"1.0.0\" /></ItemGroup></Project>\n",
        AiSignalKind::Dependency,
        "Microsoft.SemanticKernel",
    ),
    (
        "build.sbt",
        "libraryDependencies += \"dev.langchain4j\" % \"langchain4j\" % \"0.30.0\"\n",
        AiSignalKind::Dependency,
        "dev.langchain4j",
    ),
    (
        "supabase/functions/deno.jsonc",
        "{\n  // the edge functions' imports\n  \"imports\": { \"openai\": \"npm:openai@4.52.0\" }\n}\n",
        AiSignalKind::DenoImport,
        "npm:openai",
    ),
    (
        "deno.json",
        "{ \"imports\": { \"anthropic\": \"npm:@anthropic-ai/sdk@0.30.0\" } }\n",
        AiSignalKind::DenoImport,
        "npm:@anthropic-ai/sdk",
    ),
];

#[test]
fn each_dependency_file_type_the_inspection_does_not_read_arms_ai_app_in_a_real_scan() {
    for (path, content, kind, library) in AI_MANIFESTS {
        let stack = scanned_stack(&[(path, content), ("src/main.ts", "export {};\n")]);
        let want = AiSignal {
            file: path.to_string(),
            library: library.to_string(),
            kind: *kind,
        };
        assert_eq!(stack.ai_signals, vec![want], "{path}: {stack:?}");
        assert!(
            stack.frameworks.iter().any(|f| f == "AI app"),
            "{path}: {stack:?}"
        );
    }
}

#[test]
fn every_such_file_in_one_repo_is_found_once() {
    let mut files: Vec<(&str, &str)> = AI_MANIFESTS.iter().map(|(p, c, _, _)| (*p, *c)).collect();
    files.push(("src/main.ts", "export {};\n"));
    let stack = scanned_stack(&files);
    assert_eq!(stack.ai_signals.len(), AI_MANIFESTS.len(), "{stack:?}");
}

/// The non-AI twin of every file above, with the framework each names.
const PLAIN_MANIFESTS: &[(&str, &str)] = &[
    ("Pipfile", "[packages]\nflask = \"*\"\n"),
    (
        "go.mod",
        "module acme/app\n\ngo 1.22\n\nrequire github.com/gin-gonic/gin v1.9.1\n",
    ),
    ("Gemfile", "source \"https://rubygems.org\"\ngem \"rails\"\n"),
    (
        "src/Api/Api.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk.Web\"><ItemGroup><PackageReference Include=\"Microsoft.AspNetCore.OpenApi\" Version=\"8.0.0\" /></ItemGroup></Project>\n",
    ),
    (
        "src/Lib/Lib.fsproj",
        "<Project><ItemGroup><PackageReference Include=\"FSharp.Core\" Version=\"8.0.0\" /></ItemGroup></Project>\n",
    ),
    (
        "src/Legacy/Legacy.vbproj",
        "<Project><ItemGroup><PackageReference Include=\"Newtonsoft.Json\" Version=\"13.0.0\" /></ItemGroup></Project>\n",
    ),
    (
        "Directory.Packages.props",
        "<Project><ItemGroup><PackageVersion Include=\"Serilog\" Version=\"3.0.0\" /></ItemGroup></Project>\n",
    ),
    (
        "build.sbt",
        "libraryDependencies += \"com.typesafe.akka\" %% \"akka-http\" % \"10.5.0\"\n",
    ),
    (
        "supabase/functions/deno.jsonc",
        "{ \"imports\": { \"std/\": \"https://deno.land/std@0.224.0/\" } }\n",
    ),
];

#[test]
fn a_repo_with_no_ai_library_reads_counts_and_detects_exactly_what_it_did_before() {
    let mut files: Vec<(&str, &str)> = PLAIN_MANIFESTS.to_vec();
    files.push(("src/main.ts", "export const a = 1;\n"));
    let dir = write_repo(&files);
    let none = crate::onboard::scope::RepoScope::none();
    let extracted = crate::onboard::read_local_repo_files(dir.path(), &none).unwrap();

    // The inspection reads and bills the same files: none of the manifests is read.
    let read: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(read, ["src/main.ts"]);
    // Coverage lists them as before, and `go.mod` too since #862 (it was a type not recognized
    // before; it is now a listed type the runtime audit reads for its `go` directive), and
    // `build.sbt` since #996 (stack detection reads it for Spring, so it is a known type).
    assert_eq!(
        extracted.not_inspected,
        [
            "Directory.Packages.props",
            "Gemfile",
            "Pipfile",
            "build.sbt",
            "go.mod",
            "src/Api/Api.csproj",
            "src/Legacy/Legacy.vbproj",
            "src/Lib/Lib.fsproj",
        ]
    );
    // The stack is the one the inspected files alone give: no AI app and no framework the
    // manifests name (they are handed to AI detection only). The exceptions are the manifests in
    // `READ_FOR_FRAMEWORK_DETECTION` (`go.mod`, #862; the .NET project files and `Pipfile`, #996
    // item 2), which add exactly the frameworks they name and no language: Gin and Go modules
    // from `go.mod`, .NET and ASP.NET from the `.csproj` and `.fsproj`, Flask from the
    // `Pipfile`. The `build.sbt` here names Akka, which no detector knows.
    let before = super::detect_stack("acme/app", &extracted.files);
    let after = scanned_stack(&files);
    assert_eq!(after.languages, before.languages);
    let added: Vec<&str> = after
        .frameworks
        .iter()
        .filter(|f| !before.frameworks.contains(f))
        .map(String::as_str)
        .collect();
    assert_eq!(
        added,
        [".NET", "ASP.NET", "Flask", "Gin", "Go modules"],
        "{after:?}"
    );
    assert!(
        before
            .frameworks
            .iter()
            .all(|f| after.frameworks.contains(f)),
        "{after:?}"
    );
    assert_eq!(after.chain_libraries, before.chain_libraries);
    assert!(after.ai_signals.is_empty());
    assert!(!after.frameworks.iter().any(|f| f == "AI app"), "{after:?}");
}

#[test]
fn a_manifest_reaches_ai_detection_only_never_another_detector() {
    let stack = scanned_stack(&[(
        "Gemfile",
        "source \"https://rubygems.org\"\ngem \"rails\"\ngem \"ruby-openai\"\n",
    )]);
    assert_eq!(stack.ai_signals, vec![dependency("Gemfile", "ruby-openai")]);
    assert_eq!(stack.frameworks, ["AI app"], "{stack:?}");
    assert!(stack.languages.is_empty(), "{stack:?}");
}

#[test]
fn a_manifest_excluded_by_agreement_in_a_noise_folder_or_over_the_size_limit_is_not_opened() {
    let big = format!(
        "[packages]\nopenai = \"*\"\n# {}\n",
        "x".repeat(crate::onboard::files::MAX_FILE_BYTES)
    );
    let dir = write_repo(&[
        ("Gemfile", "gem \"ruby-openai\"\n"),
        ("vendor/bundle/x/Gemfile", "gem \"ruby-openai\"\n"),
        (
            "node_modules/x/go.mod",
            "require github.com/openai/openai-go v1\n",
        ),
        ("big/Pipfile", &big),
        ("src/main.ts", "export {};\n"),
    ]);
    let none = crate::onboard::scope::RepoScope::none();
    let extracted = crate::onboard::read_local_repo_files(dir.path(), &none).unwrap();
    assert_eq!(extracted.ai_detection_only, ["Gemfile"]);

    let scope = crate::onboard::scope::ScanScope::from_patterns(&["app/Gemfile".to_string()])
        .unwrap()
        .for_repo("acme/app");
    let excluded = crate::onboard::read_local_repo_files(dir.path(), &scope).unwrap();
    assert!(excluded.ai_detection_only.is_empty());
    assert_eq!(excluded.excluded_by_agreement, ["Gemfile"]);
}

#[test]
fn a_manifest_gone_linked_or_grown_past_the_limit_after_the_walk_is_left_out() {
    let dir = write_repo(&[
        ("Gemfile", "gem \"ruby-openai\"\n"),
        (
            "Pipfile",
            &"x".repeat(crate::onboard::files::MAX_FILE_BYTES + 1),
        ),
    ]);
    let outside = write_repo(&[("go.mod", "require github.com/openai/openai-go v1\n")]);
    std::os::unix::fs::symlink(outside.path().join("go.mod"), dir.path().join("go.mod")).unwrap();
    let paths: Vec<String> = ["Gemfile", "Pipfile", "go.mod", "gone/build.sbt"]
        .iter()
        .map(|p| p.to_string())
        .collect();
    assert_eq!(
        crate::onboard::files::read_for_ai_detection(dir.path(), &paths),
        vec![("Gemfile".to_string(), "gem \"ruby-openai\"\n".to_string())]
    );
}

/// Every dependency file AI detection parses is in a real inspection: read by the reader or named
/// for AI detection only. The crate docs of `camerata-ai-detect` and TECHNICAL.md list the two
/// groups.
#[test]
fn every_dependency_file_ai_detection_parses_reaches_it_in_a_real_inspection() {
    use crate::onboard::files::is_admissible_text;
    for read in [
        "package.json",
        "requirements.txt",
        "requirements-dev.txt",
        "pyproject.toml",
        "Cargo.toml",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "deno.json",
        "import_map.json",
        "import-map.json",
    ] {
        assert!(is_admissible_text(read), "{read} should be read");
        assert!(super::is_ai_dependency_file(read), "{read}");
    }
    for detection_only in [
        "Pipfile",
        "go.mod",
        "Gemfile",
        "build.sbt",
        "deno.jsonc",
        "App.csproj",
        "App.fsproj",
        "App.vbproj",
        "Directory.Packages.props",
    ] {
        assert!(
            !is_admissible_text(detection_only),
            "{detection_only} is read now: update the docs"
        );
        assert!(
            super::is_ai_dependency_file(detection_only),
            "{detection_only}"
        );
    }
    // Source files and lockfiles are not dependency files.
    for other in ["src/main.ts", "package-lock.json", "go.sum", "Gemfile.lock"] {
        assert!(!super::is_ai_dependency_file(other), "{other}");
    }
}

/// #725 round 1, must-fix 2 (b): every dependency file the reader leaves out is kept with why, in
/// the order it was named, so the AI coverage statement names it rather than dropping it.
#[test]
fn a_manifest_left_out_is_named_with_why() {
    let dir = write_repo(&[
        ("Gemfile", "gem \"ruby-openai\"\n"),
        (
            "Pipfile",
            &"x".repeat(crate::onboard::files::MAX_FILE_BYTES + 1),
        ),
    ]);
    std::fs::write(dir.path().join("build.sbt"), [0xc3_u8, 0x28, 0xa0, 0xa1]).unwrap();
    let outside = write_repo(&[("go.mod", "require github.com/openai/openai-go v1\n")]);
    std::os::unix::fs::symlink(outside.path().join("go.mod"), dir.path().join("go.mod")).unwrap();
    let paths: Vec<String> = [
        "Gemfile",
        "Pipfile",
        "build.sbt",
        "go.mod",
        "gone/Cargo.toml",
    ]
    .iter()
    .map(|p| p.to_string())
    .collect();
    let got = crate::onboard::files::read_ai_detection_files(dir.path(), &paths);
    assert_eq!(
        got.read,
        vec![("Gemfile".to_string(), "gem \"ruby-openai\"\n".to_string())]
    );
    let left_out: Vec<(&str, &str)> = got
        .left_out
        .iter()
        .map(|f| (f.file.as_str(), f.reason.as_str()))
        .collect();
    assert_eq!(
        left_out,
        [
            ("Pipfile", "it is over the 1 MB read limit"),
            ("build.sbt", "it is not UTF-8 text"),
            (
                "go.mod",
                "it is reached through a link, which the inspection does not follow"
            ),
            (
                "gone/Cargo.toml",
                "it was no longer in the repository when it was opened"
            ),
        ]
    );
}

/// The scan records each dependency file it could not open on the repo's stack (#725), so the
/// statement reads it from the run's own record. The walk names a `go.mod` that is not text for
/// AI detection (it checks the name and the size), and the reader leaves it out.
#[test]
fn the_scan_records_a_manifest_it_could_not_open_on_the_stack() {
    let dir = write_repo(&[("src/main.ts", "export {};\n")]);
    std::fs::write(dir.path().join("go.mod"), [0xc3_u8, 0x28, 0xa0, 0xa1]).unwrap();
    let sources = vec![("acme/app".to_string(), dir.path().to_path_buf())];
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let report = runtime.block_on(crate::onboard::scan_repos(
        &sources,
        Vec::new(),
        &crate::onboard::scope::ScanScope::none(),
    ));
    let named: Vec<(&str, &str)> = report.stacks[0]
        .ai_files_not_read
        .iter()
        .map(|f| (f.file.as_str(), f.reason.as_str()))
        .collect();
    assert_eq!(named, [("go.mod", "it is not UTF-8 text")]);
}

/// Since #996 the walk also names manifests read for framework detection only (a `.sln`). One the
/// reader cannot open says nothing about AI use, so the stack does not name it as not read for AI
/// detection; a dependency file AI detection parses still is.
#[test]
fn a_framework_only_manifest_left_out_is_not_named_for_ai_detection() {
    let dir = write_repo(&[("src/main.ts", "export {};\n")]);
    std::fs::write(dir.path().join("App.sln"), [0xc3_u8, 0x28, 0xa0, 0xa1]).unwrap();
    std::fs::write(dir.path().join("go.mod"), [0xc3_u8, 0x28, 0xa0, 0xa1]).unwrap();
    let extracted = crate::onboard::read_local_repo_files(
        dir.path(),
        &crate::onboard::scope::RepoScope::none(),
    )
    .unwrap();
    assert!(
        extracted.ai_detection_only.iter().any(|p| p == "App.sln"),
        "the walk names the .sln for detection: {:?}",
        extracted.ai_detection_only
    );
    let sources = vec![("acme/app".to_string(), dir.path().to_path_buf())];
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let report = runtime.block_on(crate::onboard::scan_repos(
        &sources,
        Vec::new(),
        &crate::onboard::scope::ScanScope::none(),
    ));
    let named: Vec<&str> = report.stacks[0]
        .ai_files_not_read
        .iter()
        .map(|f| f.file.as_str())
        .collect();
    assert_eq!(named, ["go.mod"]);
}
