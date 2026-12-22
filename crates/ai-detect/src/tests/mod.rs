//! The tests of AI detection, all through [`crate::ai_signals`], the entry stack detection calls
//! for every file. The server keeps a small set through `detect_stack` and the real file reader.

mod checked;
mod ecosystems;
mod edge;
mod providers;
mod tables;

use crate::{ai_signals, AiSignal, AiSignalKind};

/// The signals of a repo holding these files, in the order stack detection lists them (by kind,
/// then file, then library; each once), so a case does not depend on the order inside one file.
pub(super) fn signals(pairs: &[(&str, &str)]) -> Vec<AiSignal> {
    let mut all: Vec<AiSignal> = pairs
        .iter()
        .flat_map(|(path, content)| {
            let file = path.rsplit_once('/').map(|(_, f)| f).unwrap_or(path);
            ai_signals(path, file, content, &content.to_ascii_lowercase())
        })
        .collect();
    all.sort_by(|a, b| (a.kind, &a.file, &a.library).cmp(&(b.kind, &b.file, &b.library)));
    all.dedup();
    all
}

/// Whether these files arm the `AI app` family: some file gives a signal.
pub(super) fn arms(pairs: &[(&str, &str)]) -> bool {
    !signals(pairs).is_empty()
}

pub(super) fn signal(file: &str, library: &str, kind: AiSignalKind) -> AiSignal {
    AiSignal {
        file: file.to_string(),
        library: library.to_string(),
        kind,
    }
}

/// `is_dependency_file` names exactly the files the parsers read (the reader asks it which files
/// to open for AI detection only).
#[test]
fn is_dependency_file_names_every_parsed_file_and_nothing_else() {
    for file in [
        "package.json",
        "Pipfile",
        "pyproject.toml",
        "go.mod",
        "Cargo.toml",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "build.sbt",
        "Gemfile",
        "Directory.Packages.props",
        "deno.json",
        "deno.jsonc",
        "import_map.json",
        "import-map.json",
        "requirements.txt",
        "requirements-dev.txt",
        "App.csproj",
        "App.fsproj",
        "App.vbproj",
    ] {
        assert!(crate::is_dependency_file(file), "{file}");
    }
    for file in [
        "package-lock.json",
        "requirements.in",
        "notes.txt",
        "Gemfile.lock",
        "go.sum",
        "libs.versions.toml",
        "index.ts",
        "README.md",
        "App.sln",
    ] {
        assert!(!crate::is_dependency_file(file), "{file}");
    }
}
