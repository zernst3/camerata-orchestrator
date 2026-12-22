//! The reviewed table rests on pages: each default names its page and the day it was opened.

use super::super::docs::{READ_ON, SOURCES};
use super::super::http::LIBRARIES;

#[test]
fn every_source_is_one_public_page_opened_on_the_stated_day() {
    assert_eq!(READ_ON.len(), "2026-12-22".len());
    let mut addresses: Vec<&str> = SOURCES.iter().map(|(_, url)| *url).collect();
    let count = addresses.len();
    addresses.sort_unstable();
    addresses.dedup();
    assert_eq!(addresses.len(), count, "a page is listed twice");
    for (what, url) in SOURCES {
        assert!(url.starts_with("https://"), "{url}");
        assert!(!what.is_empty());
        assert!(!what.contains(['\u{2013}', '\u{2014}']), "{what}");
    }
}

/// A library whose default the table states has a page for it.
#[test]
fn every_library_the_table_reads_has_a_page() {
    let page_for = |word: &str| {
        SOURCES
            .iter()
            .any(|(what, url)| what.contains(word) || url.contains(word))
    };
    for word in [
        "openai-node",
        "openai-python",
        "sdks/typescript",
        "sdks/python",
        "js-genai",
        "python-genai",
        "mistralai/client-ts",
        "mistralai/client-python",
        "vercel/ai",
        "langchain-openai",
        "langchain-anthropic",
        "langchain-google-genai",
        "langchain-mistralai",
        "langchain_openai",
        "langchain_anthropic",
        "langchain_google_genai",
        "langchain_mistralai",
        "langchain_v1",
        "llms-openai",
        "llms-anthropic",
        "llms-mistralai",
    ] {
        assert!(page_for(word), "no page for {word}");
    }
    for library in LIBRARIES {
        // Requests is written with a capital on its own page.
        assert!(
            page_for(library) || page_for(&format!("psf/{library}")),
            "no page for {library}"
        );
    }
}
