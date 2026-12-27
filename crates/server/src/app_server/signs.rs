//! Whether the code of a run shows both ends that are compared (#1776): a call an app makes, and a
//! server that answers one. Without both there is nothing to compare, and asking the agents for the
//! lists would only cost.
//!
//! The signs are read by code, and in doubt they say yes: one too many costs a list, one too few
//! leaves an app uncompared. In a language that servers are written in, code counts as a server
//! unless nothing in it can answer ([`cannot_answer`]). In the languages of apps a server needs a
//! sign of its own, because a client's page routing is none. A file that is left out and may hold a
//! server counts too ([`super::not_listed::may_hold_a_server`]).

use std::path::PathBuf;
use std::sync::LazyLock;

use regex::Regex;

use super::not_listed::{holds_no_code, may_hold_a_server};
use crate::onboard::files::read_local_repo_files;
use crate::onboard::scope::ScanScope;

mod patterns;
use patterns::{
    pattern, CALL, DESCRIPTION, OTHER_SERVER, SCRIPT_MAY_ANSWER, SCRIPT_SERVER,
    SERVER_IN_AN_APP_LANGUAGE, SERVER_PACKAGES,
};

/// What the report says of the rule when nothing was compared. It is no fault of the app, and it is
/// never read as clean.
pub(crate) const NOTHING_TO_COMPARE: &str =
    "there was nothing to compare: no call to a server of this inspection was seen";

/// The ends the code read so far shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Signs {
    calls: bool,
    answers: bool,
}

impl Signs {
    pub(crate) fn both(self) -> bool {
        self.calls && self.answers
    }

    /// Read one repository. `left_out_may_answer` says whether a server may stand in a file of it
    /// that the inspection leaves out.
    pub(crate) fn add(&mut self, files: &[(String, String)], left_out_may_answer: bool) {
        self.answers |= left_out_may_answer;
        let phone = phone_modules(files);
        for (path, text) in files.iter().filter(|(path, _)| !holds_no_code(path)) {
            if self.both() {
                return;
            }
            self.calls = self.calls || CALL.is_match(text);
            self.answers = self.answers || may_answer(path, text, &phone);
        }
    }

    /// Read every source of a run, before the first of them is reviewed. One that can't be read says
    /// nothing here; the inspection reports it.
    pub(crate) async fn of_sources(sources: &[(String, PathBuf)], scope: &ScanScope) -> Self {
        let mut signs = Self::default();
        for (repo, root) in sources {
            let (root, scope) = (root.clone(), scope.for_repo(repo.trim()));
            let read = tokio::task::spawn_blocking(move || {
                read_local_repo_files(&root, &scope).map(|found| {
                    let left_out = may_hold_a_server(&root, &found);
                    (found.files, left_out)
                })
            });
            if let Ok(Ok((files, left_out))) = read.await {
                signs.add(&files, left_out);
            }
            if signs.both() {
                break;
            }
        }
        signs
    }
}

const SCRIPT: &[&str] = &[
    "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "vue", "svelte", "astro", "html",
];
const APP_LANGUAGES: &[&str] = &["swift", "kt", "kts", "dart", "m", "mm"];
const SERVER_LANGUAGES: &[&str] = &["go", "java", "py", "php", "rb", "rs", "cs", "scala"];
const DATA: &[&str] = &["json", "jsonc", "json5", "yaml", "yml", "toml", "xml"];

fn ending(path: &str) -> String {
    let ending = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    ending.unwrap_or_default()
}

/// Whether the file shows a server: not only that it may be one.
pub(super) fn shows_a_server(path: &str, text: &str) -> bool {
    let ending = ending(path);
    let is = |list: &[&str]| list.contains(&ending.as_str());
    if is(DATA) || holds_no_code(path) {
        false
    } else if is(SCRIPT) {
        SCRIPT_SERVER.is_match(text)
    } else if is(APP_LANGUAGES) {
        SERVER_IN_AN_APP_LANGUAGE.is_match(text)
    } else {
        OTHER_SERVER.is_match(text)
    }
}

/// Whether a server may stand in the file. `phone` are the folders of Android apps.
fn may_answer(path: &str, text: &str, phone: &[&str]) -> bool {
    let ending = ending(path);
    let is = |list: &[&str]| list.contains(&ending.as_str());
    if is(DATA) {
        let name = path.rsplit('/').next().unwrap_or(path);
        return name.starts_with("serverless.")
            || DESCRIPTION.is_match(text)
            || (name == "package.json" && SERVER_PACKAGES.is_match(text));
    }
    if is(SCRIPT) && (SERVER_FOLDER.is_match(path) || SCRIPT_MAY_ANSWER.is_match(text)) {
        return true;
    }
    shows_a_server(path, text) || (is(SERVER_LANGUAGES) && !cannot_answer(path, text, phone))
}

/// Folders and files that a host or a framework runs as a server, whatever stands in them.
static SERVER_FOLDER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?x)
        (?:^|/)(?:server|backend|lambdas?)/ | (?:^|/)\+(?:server|page\.server|layout\.server)\.
        | (?:^|/)pages/api/ | (?:^|/)app/(?:[^/]+/)*route\.[cm]?[jt]s$
        | (?:^|/)(?:netlify|supabase|firebase)/functions/
        | ^(?:(?:apps|packages|services)/[^/]+/)?(?:api|functions)/",
    )
});

/// The proof that code in a server's language is none: it holds nothing that runs, it is part of an
/// app on a phone or a desktop, or it is a tool beside the app and shows no sign of a server
/// ([`OTHER_SERVER`], asked before).
fn cannot_answer(path: &str, text: &str, phone: &[&str]) -> bool {
    static HELPER: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?xi)
            (?:^|/)(?:scripts?|tools?|tooling|ci|hack|bin|tests?|__tests__|specs?|e2e|fixtures?
                     |testdata|migrations?|alembic|docs?|examples?|benchmarks?|fastlane|formula
                     |src-tauri|\.[^/]+)/
            | (?:^|/)(?:setup|conftest|noxfile|fabfile|build)\.(?:py|rs)$
            | (?:^|/)test_[^/]*\.py$ | [_.-](?:test|tests|spec)\.\w+$ | Tests?\.(?:java|cs|scala)$",
        )
    });
    static APP_WITH_A_SCREEN: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?mx)
            ^\s*import\s+(?:static\s+)?(?:android|androidx|com\.facebook\.react|io\.flutter|javafx)\.
            | ^\s*using\s+(?:UnityEngine|UnityEditor|Xamarin|Microsoft\.Maui|System\.Windows)\b
            | ^\s*(?:import|from)\s+(?:tkinter|PyQt\d|PySide\d|kivy)\b",
        )
    });
    phone.iter().any(|module| path.starts_with(module))
        || HELPER.is_match(path)
        || APP_WITH_A_SCREEN.is_match(text)
        || runs_nothing(text)
}

/// Whether a file holds only empty lines, comments, a package line and imports (`__init__.py`).
fn runs_nothing(text: &str) -> bool {
    const NOTHING: &[&str] = &[
        "#", "//", "/*", "*", "\"\"\"", "package ", "import ", "from ", "using ",
    ];
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    // An attribute of Rust and of PHP begins like a comment.
    lines.all(|l| {
        l == "<?php" || (!l.starts_with("#[") && NOTHING.iter().any(|start| l.starts_with(start)))
    })
}

/// The folders of the Android apps in a repository: Java there runs on a phone.
fn phone_modules(files: &[(String, String)]) -> Vec<&str> {
    let manifests = files
        .iter()
        .filter_map(|(path, _)| path.strip_suffix("AndroidManifest.xml"));
    let modules = manifests.map(|folder| match folder.rfind("src/") {
        Some(at) => &folder[..at],
        None => folder,
    });
    // A manifest at the top would call the whole repository a phone app.
    modules.filter(|folder| !folder.is_empty()).collect()
}

#[cfg(test)]
mod tests;
