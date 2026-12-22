//! Every rule source that cites a document of this repository names a file that exists (#1221).
//!
//! `camerata corpus check-sources` checks the web addresses on demand. This is the part of the
//! link check that needs no network, so it runs with every test run.

use std::path::{Component, Path};

use camerata_rules::{load_corpus, DEFAULT_CORPUS_PATH};

#[tokio::test]
async fn every_cited_repository_document_exists() {
    let corpus = load_corpus(Path::new(DEFAULT_CORPUS_PATH))
        .await
        .expect("the corpus loads");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

    let mut checked = 0;
    let mut missing: Vec<String> = Vec::new();
    for rule in corpus.iter() {
        for source in &rule.sources {
            let url = source.url.trim();
            if url.starts_with("http://") || url.starts_with("https://") {
                continue;
            }
            checked += 1;
            let path = Path::new(url.split('#').next().unwrap_or(url));
            let inside = path.components().all(|c| matches!(c, Component::Normal(_)));
            if !(inside && root.join(path).is_file()) {
                missing.push(format!("{}: {url}", rule.id.0));
            }
        }
    }
    assert!(checked > 0, "some rule cites a repository document");
    assert!(
        missing.is_empty(),
        "these rules cite a document that is not in the repository:\n  {}",
        missing.join("\n  ")
    );
}
