//! Camerata's own parts (#1078): every crate, package, tool and runtime the build is made of, and
//! the advisory exceptions `deny.toml` held when it was built. Shared by the server (which embeds
//! the list at build time) and the About screen.

use serde::{Deserialize, Serialize};

/// The id of a published advisory (`RUSTSEC-2026-0001`, `GHSA-...`, `CVE-...`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AdvisoryId(pub String);

impl AdvisoryId {
    /// The id as published.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for AdvisoryId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where a part comes from. The advisory databases name the first three the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Ecosystem {
    /// A Rust crate in `Cargo.lock`.
    #[serde(rename = "crates.io")]
    CratesIo,
    /// A package of the pinned eslint tooling.
    #[serde(rename = "npm")]
    Npm,
    /// A Python package of the pinned semgrep tooling.
    #[serde(rename = "PyPI")]
    PyPi,
    /// A tool or runtime Camerata downloads at a pinned version.
    #[serde(rename = "tool")]
    Tool,
}

impl Ecosystem {
    /// Every ecosystem, in the order the screen lists them.
    pub const ALL: [Ecosystem; 4] = [Self::CratesIo, Self::Npm, Self::PyPi, Self::Tool];

    /// The words the screen shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::CratesIo => "Rust crates",
            Self::Npm => "JavaScript packages",
            Self::PyPi => "Python packages",
            Self::Tool => "Pinned tools and runtimes",
        }
    }
}

/// One part of the build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnPart {
    pub ecosystem: Ecosystem,
    pub name: String,
    pub version: String,
    /// Where it was fetched from (a registry or the project's release page). `None` for a crate
    /// of this workspace, which is not published and has no advisories.
    pub source: Option<String>,
}

/// An advisory the build accepted in `deny.toml`. Valid for that build only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildException {
    pub id: AdvisoryId,
    pub reason: String,
}

/// Everything a build is made of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnParts {
    pub parts: Vec<OwnPart>,
    pub build_exceptions: Vec<BuildException>,
}

impl OwnParts {
    /// How many parts each ecosystem holds, in [`Ecosystem::ALL`] order.
    pub fn counts(&self) -> Vec<(Ecosystem, usize)> {
        Ecosystem::ALL
            .iter()
            .map(|e| (*e, self.of(*e).count()))
            .collect()
    }

    /// The parts of one ecosystem.
    pub fn of(&self, ecosystem: Ecosystem) -> impl Iterator<Item = &OwnPart> {
        self.parts.iter().filter(move |p| p.ecosystem == ecosystem)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn counts_are_per_ecosystem_in_order() {
        let part = |ecosystem, name: &str| OwnPart {
            ecosystem,
            name: name.to_string(),
            version: "1".to_string(),
            source: None,
        };
        let parts = OwnParts {
            parts: vec![
                part(Ecosystem::Tool, "t"),
                part(Ecosystem::CratesIo, "a"),
                part(Ecosystem::CratesIo, "b"),
            ],
            build_exceptions: Vec::new(),
        };
        assert_eq!(
            parts.counts(),
            vec![
                (Ecosystem::CratesIo, 2),
                (Ecosystem::Npm, 0),
                (Ecosystem::PyPi, 0),
                (Ecosystem::Tool, 1)
            ]
        );
    }

    #[test]
    fn ecosystems_are_named_as_the_advisory_databases_name_them() {
        let names: Vec<String> = Ecosystem::ALL
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect();
        assert_eq!(names, ["\"crates.io\"", "\"npm\"", "\"PyPI\"", "\"tool\""]);
    }
}
