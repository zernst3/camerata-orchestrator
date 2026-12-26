//! The earlier inspection as a client package names it (#418): one README line, and the same facts
//! as fields of `manifest.json` and `json/inspection.json`. Every surface is rendered from
//! [`EarlierNamed`], and [`problems`] holds a finished package to it.
//!
//! It holds only what a client may read: the date and the commit per repository. The inspection's
//! id, the run and every local folder stay out.

use std::collections::BTreeMap;

use camerata_api_types::package_paths::{INSPECTION_JSON, MANIFEST_JSON, README_TXT};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::EarlierInspection;
use crate::release_gate::Problem;

/// The key of the fields in both JSON files.
pub const KEY: &str = "earlier_inspection";

/// How the README line starts. No other README line starts like it.
const OPENING: &str = "This inspection continues from the inspection of ";

/// What the gate says for a package that names the earlier inspection wrongly or not at all.
pub const NOT_NAMED: &str = "the package does not name the earlier inspection that is on record";

/// A repository and the commit the earlier inspection read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedRepo {
    pub name: String,
    pub commit: String,
}

/// The earlier inspection in a client's words. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EarlierNamed {
    /// `YYYY-MM-DD`.
    pub inspection_date: String,
    pub repos: Vec<NamedRepo>,
}

impl EarlierNamed {
    #[must_use]
    pub fn of(earlier: &EarlierInspection) -> Self {
        Self {
            inspection_date: earlier.inspected_at.chars().take(10).collect(),
            repos: earlier
                .repos
                .iter()
                .map(|pair| NamedRepo {
                    name: pair.repo.clone(),
                    commit: pair.from.as_str().to_string(),
                })
                .collect(),
        }
    }

    /// "This inspection continues from the inspection of November 2, 2026 (acme/web at commit
    /// 1111...)."
    #[must_use]
    pub fn readme_line(&self) -> String {
        let repos: Vec<String> = self
            .repos
            .iter()
            .map(|r| format!("{} at commit {}", r.name, r.commit))
            .collect();
        format!(
            "{OPENING}{} ({}).",
            long_day(&self.inspection_date),
            crate::report_export::counts_prose::join_and(&repos)
        )
    }
}

/// `2026-11-02` or a full time as `November 2, 2026`; anything else as given.
#[must_use]
pub fn long_day(date: &str) -> String {
    date.get(..10)
        .and_then(|day| chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
        .map_or_else(
            || date.to_string(),
            |day| day.format("%B %-d, %Y").to_string(),
        )
}

/// Where the package `entries` fails to name `expected`, or names an earlier inspection although
/// none is on record.
#[must_use]
pub fn problems(
    entries: &BTreeMap<String, Vec<u8>>,
    expected: Option<&EarlierNamed>,
) -> Vec<Problem> {
    let readme = entries.get(README_TXT).map(|b| String::from_utf8_lossy(b));
    let lines: Vec<&str> = readme
        .iter()
        .flat_map(|text| text.lines())
        .filter(|line| line.starts_with(OPENING))
        .collect();
    let in_json = |file: &str, at: &dyn Fn(&Value) -> Value| {
        entries
            .get(file)
            .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
            .map_or(Value::Null, |doc| at(&doc))
    };
    let manifest = in_json(MANIFEST_JSON, &|doc| doc["inspection"][KEY].clone());
    let inspection = in_json(INSPECTION_JSON, &|doc| doc[KEY].clone());

    let wanted_line = expected.map(EarlierNamed::readme_line);
    let wanted = expected.map_or(Value::Null, |named| serde_json::json!(named));
    let mut out = Vec::new();
    let mut check = |right: bool, file: &str, place: &str| {
        if !right {
            out.push(Problem::new(file, place, NOT_NAMED, None));
        }
    };
    check(
        lines == wanted_line.as_deref().into_iter().collect::<Vec<_>>(),
        README_TXT,
        "earlier inspection",
    );
    check(manifest == wanted, MANIFEST_JSON, KEY);
    check(inspection == wanted, INSPECTION_JSON, KEY);
    out
}

#[cfg(test)]
#[path = "naming_tests.rs"]
mod tests;
