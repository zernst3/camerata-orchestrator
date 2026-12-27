//! The name of a repository outside GitHub, as a client reads it.
//!
//! A folder that is not on GitHub is filed as `non_github/<name>`: the owner is one no GitHub
//! account can have, so nothing aimed at such a name can reach another person's repository
//! ([`crate::workspace::NON_GITHUB_OWNER`]). That owner is ours and says nothing to a client, so a
//! package prints `<name>` alone. The name is changed once, on the copy the package is built from,
//! and every file reads that copy; the stored inspection keeps the full name.
//!
//! A row's site key holds the repository's name, and the decisions are filed under it. A key is
//! never printed (a client reads its hash, [`super::site_id`]) and stays as it is.

use std::borrow::Cow;

use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;

use crate::client_text::ClientPaths;
use crate::onboard::ScanReport;
use crate::workspace::{is_non_github_repo, NON_GITHUB_OWNER};

/// `repo` as a client reads it.
pub(crate) fn client_repo_name(repo: &str) -> &str {
    repo.split_once('/')
        .filter(|(owner, name)| *owner == NON_GITHUB_OWNER && !name.is_empty())
        .map_or(repo, |(_, name)| name)
}

/// Whether `report` names a repository a client reads by a shorter name.
pub(super) fn has_other_names(report: &ScanReport) -> bool {
    report.repos.iter().any(|r| is_non_github_repo(r))
        || report
            .repos_not_inspected
            .iter()
            .any(|(r, _)| is_non_github_repo(r))
}

/// `value` with the short name in every text of it but the keys of rows. Every place that can name
/// a repository is reached, a field added tomorrow included, because the whole value is walked in
/// the form it is saved in.
///
/// A path in `paths`, the names of the client's own files, stays as it is: a folder at the top of a
/// repository may have the name of our owner.
pub(super) fn renamed<T: Serialize + DeserializeOwned>(
    value: &T,
    paths: &ClientPaths,
) -> anyhow::Result<T> {
    let mut saved = serde_json::to_value(value)?;
    rename_in(&mut saved, paths);
    Ok(serde_json::from_value(saved)?)
}

fn rename_in(value: &mut Value, paths: &ClientPaths) {
    match value {
        Value::String(text) => {
            if let Cow::Owned(new) = renamed_text(text, paths) {
                *text = new;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| rename_in(v, paths)),
        Value::Object(map) => {
            let keyed_by_repo = map
                .keys()
                .any(|key| matches!(renamed_text(key, paths), Cow::Owned(_)));
            if keyed_by_repo {
                *map = std::mem::take(map)
                    .into_iter()
                    .map(|(key, item)| (renamed_text(&key, paths).into_owned(), item))
                    .collect();
            }
            map.values_mut().for_each(|v| rename_in(v, paths));
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// `text` with the short name, unless it is the key of a row (the only text with a NUL in it).
fn renamed_text<'t>(text: &'t str, paths: &ClientPaths) -> Cow<'t, str> {
    static OWNER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        // Not inside a path: a folder of the client's may have any name.
        regex::Regex::new(&format!(
            r"(?P<before>^|[^\w/.-]){NON_GITHUB_OWNER}/(?P<name>[\w.-])"
        ))
        .expect("a fixed pattern")
    });
    if !text.contains(NON_GITHUB_OWNER) || text.contains('\u{0}') {
        return Cow::Borrowed(text);
    }
    let short = OWNER.replace_all(text, |c: &regex::Captures<'_>| {
        let (before, name) = (&c["before"], &c["name"]);
        let whole = c.get(0).expect("a match");
        let owner = whole.start() + before.len()..whole.end() - name.len();
        if paths.hold(text, &owner) {
            whole.as_str().to_string()
        } else {
            format!("{before}{name}")
        }
    });
    if short == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(short.into_owned())
    }
}

#[cfg(test)]
#[path = "repo_names_tests.rs"]
mod tests;
