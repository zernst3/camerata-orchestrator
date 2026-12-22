#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The embedded list equals the lockfiles, the pins and `deny.toml`. The expected side is read
//! here with its own parsers (`toml`, `serde_json`), not with the build script's, so a parsing
//! slip in the script cannot agree with itself.

use std::collections::BTreeSet;

use camerata_api_types::own_parts::{Ecosystem, OwnParts};

use super::own_parts;
use crate::pinned_tools::pins::{self, ALL_ARTIFACTS, SEMGREP_VERSION};

const CARGO_LOCK: &str = include_str!("../../../../Cargo.lock");
const DENY_TOML: &str = include_str!("../../../../deny.toml");
const PACKAGE_LOCK: &str = include_str!("../../assets/eslint/package-lock.json");
const REQUIREMENTS: &str = include_str!("../../assets/semgrep/requirements.txt");

type Key = (Ecosystem, String, String);

fn expected(cargo_lock: &str, package_lock: &str, requirements: &str) -> BTreeSet<Key> {
    let mut out = BTreeSet::new();
    let lock: toml::Value = toml::from_str(cargo_lock).unwrap();
    for p in lock["package"].as_array().unwrap() {
        out.insert((
            Ecosystem::CratesIo,
            p["name"].as_str().unwrap().to_string(),
            p["version"].as_str().unwrap().to_string(),
        ));
    }
    let npm: serde_json::Value = serde_json::from_str(package_lock).unwrap();
    for (path, entry) in npm["packages"].as_object().unwrap() {
        if path.is_empty() {
            continue;
        }
        let name = entry["name"].as_str().map_or_else(
            || path.rsplit("node_modules/").next().unwrap().to_string(),
            str::to_string,
        );
        out.insert((
            Ecosystem::Npm,
            name,
            entry["version"].as_str().unwrap().to_string(),
        ));
    }
    for line in requirements.lines() {
        if line.starts_with([' ', '#', '-']) || !line.contains("==") {
            continue;
        }
        let spec = line.split([';', '\\']).next().unwrap();
        let (name, version) = spec.split_once("==").unwrap();
        out.insert((
            Ecosystem::PyPi,
            name.trim().to_string(),
            version.trim().to_string(),
        ));
    }
    for artifact in ALL_ARTIFACTS {
        let pin = pins::pins(artifact);
        out.insert((
            Ecosystem::Tool,
            pin.name.to_string(),
            pin.version.to_string(),
        ));
    }
    out.insert((
        Ecosystem::Tool,
        "semgrep".to_string(),
        SEMGREP_VERSION.to_string(),
    ));
    out
}

/// What the embedded list and the files disagree on, one line per part.
fn differences(embedded: &OwnParts, expected: &BTreeSet<Key>) -> Vec<String> {
    let have: BTreeSet<Key> = embedded
        .parts
        .iter()
        .map(|p| (p.ecosystem, p.name.clone(), p.version.clone()))
        .collect();
    expected
        .difference(&have)
        .map(|(e, n, v)| format!("missing {} {n} {v}", e.label()))
        .chain(
            have.difference(expected)
                .map(|(e, n, v)| format!("extra {} {n} {v}", e.label())),
        )
        .collect()
}

#[test]
fn the_embedded_list_equals_the_lockfiles_and_the_pins() {
    let parts = own_parts();
    assert_eq!(
        differences(parts, &expected(CARGO_LOCK, PACKAGE_LOCK, REQUIREMENTS)),
        Vec::<String>::new()
    );
    for e in Ecosystem::ALL {
        assert!(parts.of(e).count() > 0, "{e:?} is empty");
    }
}

#[test]
fn a_planted_lockfile_entry_the_build_did_not_embed_is_named() {
    let planted = format!(
        "{CARGO_LOCK}\n[[package]]\nname = \"planted-crate\"\nversion = \"9.9.9\"\n\
         source = \"registry+https://github.com/rust-lang/crates.io-index\"\n"
    );
    assert_eq!(
        differences(own_parts(), &expected(&planted, PACKAGE_LOCK, REQUIREMENTS)),
        vec!["missing Rust crates planted-crate 9.9.9".to_string()]
    );
}

#[test]
fn a_crate_keeps_the_registry_it_came_from_and_a_workspace_crate_has_none() {
    let parts = own_parts();
    let find = |name: &str| {
        parts
            .of(Ecosystem::CratesIo)
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("{name} is not embedded"))
            .source
            .clone()
    };
    assert_eq!(
        find("serde").as_deref(),
        Some("registry+https://github.com/rust-lang/crates.io-index")
    );
    assert_eq!(find("camerata-server"), None);
}

#[test]
fn the_build_time_exceptions_are_deny_tomls_ignores_with_their_reasons() {
    let deny: toml::Value = toml::from_str(DENY_TOML).unwrap();
    let want: Vec<(String, String)> = deny["advisories"]["ignore"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["id"].as_str().unwrap().to_string(),
                e["reason"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let have: Vec<(String, String)> = own_parts()
        .build_exceptions
        .iter()
        .map(|e| (e.id.0.clone(), e.reason.clone()))
        .collect();
    assert!(!want.is_empty());
    assert_eq!(have, want);
}
