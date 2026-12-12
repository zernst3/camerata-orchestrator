//! The kinds of signal detection checks, as the AI coverage statement (#725) names them. The
//! statement reads the list from the run's record, so the list and its words are pinned here.

use crate::AiSignalKind;

/// Every kind, written so a new kind does not compile until it is placed here and in the list.
fn every_kind() -> Vec<AiSignalKind> {
    let all = [
        AiSignalKind::Dependency,
        AiSignalKind::DevDependency,
        AiSignalKind::DenoImport,
        AiSignalKind::ProviderHost,
    ];
    for kind in all {
        match kind {
            AiSignalKind::Dependency
            | AiSignalKind::DevDependency
            | AiSignalKind::DenoImport
            | AiSignalKind::ProviderHost => {}
        }
    }
    all.to_vec()
}

#[test]
fn every_kind_detection_looks_for_is_in_the_checked_list_once_in_listing_order() {
    assert_eq!(AiSignalKind::CHECKED.to_vec(), every_kind());
    let mut sorted = AiSignalKind::CHECKED.to_vec();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        sorted,
        AiSignalKind::CHECKED.to_vec(),
        "listing order, each once"
    );
}

#[test]
fn each_kind_says_what_detection_looks_for_in_plain_words() {
    let words: Vec<&str> = every_kind()
        .into_iter()
        .map(AiSignalKind::checked_text)
        .collect();
    assert_eq!(
        words,
        [
            "AI libraries named in dependency files",
            "AI libraries named as dev dependencies",
            "model SDK imports in Deno code",
            "calls to known model provider hosts",
        ]
    );
}

/// What detection does not see, as the statement names it. Each line is proven below: a repo
/// whose only AI use is of that kind gives no signal, so the line is true.
#[test]
fn the_statement_names_exactly_what_detection_does_not_see() {
    assert_eq!(
        crate::NOT_DETECTED,
        [
            "a model reached through a host the provider table does not list",
            "an AI library imported in source with no dependency file entry",
            "an AI library named only in a Gradle version catalog",
            "a provider host named only in a shell script, notebook, YAML or .env file",
        ]
    );
}

#[test]
fn each_line_of_what_detection_does_not_see_is_true() {
    use super::arms;
    // A proxy host, with its twin: the provider's own host arms the family.
    let proxy = "fetch(\"https://llm.acme-proxy.example/v1/chat\", { method: \"POST\" });\n";
    assert!(!arms(&[("src/ai.ts", proxy)]));
    assert!(arms(&[(
        "src/ai.ts",
        "fetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\" });\n"
    )]));
    // An import in source with no dependency file entry.
    assert!(!arms(&[(
        "src/ai.ts",
        "import OpenAI from \"openai\";\nnew OpenAI();\n"
    )]));
    // A Gradle version catalog; its twin, the build file naming the coordinate, arms it.
    assert!(!arms(&[(
        "gradle/libs.versions.toml",
        "[libraries]\nlangchain = { module = \"dev.langchain4j:langchain4j\", version = \"1.0.0\" }\n"
    )]));
    assert!(arms(&[(
        "build.gradle",
        "dependencies {\n    implementation 'dev.langchain4j:langchain4j:1.0.0'\n}\n"
    )]));
    // A provider host in a shell script, a notebook, YAML or a .env file.
    for path in [
        "scripts/call.sh",
        "notebooks/try.ipynb",
        "deploy/app.yaml",
        ".env",
    ] {
        assert!(
            !arms(&[(path, "OPENAI_URL=https://api.openai.com/v1\n")]),
            "{path} arms the family"
        );
    }
}
