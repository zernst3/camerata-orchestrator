//! Which files of a repository belong to the app (#1776).
//!
//! Where the app and its server share one repository, a name that only the app reads would prove
//! that the server sends it. So what the server's side says is never held against a file that is
//! the app's: one that shows a page, one that calls addresses, one in a package of its own that
//! shows pages, or one in the language of the browser when the server is written in another.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use regex::Regex;

use super::shown::File;

/// Files that say where a package begins.
const PACKAGES: &[&str] = &[
    "package.json",
    "pyproject.toml",
    "requirements.txt",
    "go.mod",
    "composer.json",
    "Cargo.toml",
    "pom.xml",
    "build.gradle",
    "Gemfile",
];

/// Kinds of files that show a page.
const PAGES: &[&str] = &["tsx", "jsx", "vue", "svelte", "astro", "html"];

/// Kinds of files a browser's code is written in.
const BROWSER: &[&str] = &["ts", "js", "mjs", "cjs"];

pub struct Sides<'a> {
    /// The files that are the app's by what stands in them.
    by_text: BTreeSet<&'a str>,
    /// The folders a package begins in, and whether it shows pages.
    packages: HashMap<&'a str, bool>,
}

impl<'a> Sides<'a> {
    pub fn of(files: &HashMap<&'a str, File<'a>>) -> Self {
        let mut packages: HashMap<&'a str, bool> = HashMap::new();
        for (path, file) in files {
            let (folder, name) = split(path);
            if PACKAGES.contains(&name) {
                *packages.entry(folder).or_default() |=
                    name == "package.json" && shows_pages(file.text);
            }
        }
        Sides {
            by_text: files
                .values()
                .filter(|file| calls_or_shows_a_page(file.path, file.text))
                .map(|file| file.path)
                .collect(),
            packages,
        }
    }

    /// Whether `path` belongs to the app and not to the server whose address stands in `route`.
    pub fn is_the_apps(&self, path: &str, route: &str) -> bool {
        if path == route {
            return false;
        }
        let (own, other) = (self.package(route), self.package(path));
        let another_package = own != other && other.is_some_and(|folder| self.packages[folder]);
        let browser = |of: &str| BROWSER.contains(&kind(of)) || PAGES.contains(&kind(of));
        self.by_text.contains(path) || another_package || (browser(path) && !browser(route))
    }

    /// The folder of the package a file is in.
    fn package(&self, path: &str) -> Option<&'a str> {
        let mut folder = split(path).0;
        loop {
            if let Some((found, _)) = self.packages.get_key_value(folder) {
                return Some(found);
            }
            if folder.is_empty() {
                return None;
            }
            folder = split(folder).0;
        }
    }
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn kind(path: &str) -> &str {
    split(path).1.rsplit_once('.').map_or("", |(_, kind)| kind)
}

fn shows_pages(package: &str) -> bool {
    const SHOW: &[&str] = &[
        "react",
        "react-dom",
        "react-native",
        "preact",
        "vue",
        "nuxt",
        "svelte",
        "solid-js",
        "@angular/core",
        "next",
        "expo",
    ];
    SHOW.iter()
        .any(|name| package.contains(&format!("\"{name}\"")))
}

fn calls_or_shows_a_page(path: &str, text: &str) -> bool {
    static CALLS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?x)
            \b(?: fetch | axios(?:\.\w+)? | useFetch )\s*(?:<[^<>()]*>)?\(\s*["'`]/
            | \buse(?:Query|Mutation|SWR)\b
            | ^\s*["']use\ client["']
            "#,
        )
        .expect("a pattern of this file")
    });
    // `useInvoice.ts`: a hook.
    let name = split(path).1.strip_prefix("use");
    let hook = name.is_some_and(|rest| rest.starts_with(|c: char| c.is_uppercase()));
    PAGES.contains(&kind(path)) || hook || CALLS.is_match(text)
}
