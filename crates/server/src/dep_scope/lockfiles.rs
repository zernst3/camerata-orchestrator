//! Scope from `Pipfile.lock`, `composer.lock` and `poetry.lock` (a follow-up to #692).
//!
//! None of the three has a tree to walk: the file says which group a package was locked for. A
//! package listed as both production and unknown is production, except two cases that read
//! unknown: a Pipfile name in any top-level section other than `_meta`, `default` and `develop`,
//! or a Poetry package with `groups = ["main", "dev"]` (any group value other than exactly
//! `["main"]`). Every shape the file does not show plainly is unknown, never development:
//! development is read only from what a tool-written file proves.
//!
//! What was seen. This run had no network and no doc page was read, so each format is read only
//! from what lockfiles written by the tools themselves showed (ORCH-TRAINING-CUTOFF-1):
//!
//! * `Pipfile.lock` (Pipenv): two files shipped in installed Ansible collections, each with
//!   `_meta`, `default` and `develop` (`default` entries carry `"version": "==x.y.z"`, and
//!   `develop` was empty in both). So a `default` entry is production. Every `develop` entry is
//!   unknown because no `develop` entry was seen. A name that appears in any top-level section
//!   other than `_meta`, `default` and `develop` is unknown. Both `default` and `develop` must
//!   be objects, or nothing is claimed.
//! * `composer.lock` (Composer): no Composer-written lockfile was seen, so every entry is
//!   unknown. `packages` and `packages-dev` stay unread until a Composer-written file is seen.
//! * `poetry.lock` (Poetry): one file written by Poetry 2.2.1 (`lock-version = "2.1"`) shipped
//!   in an installed Ansible collection; every package had `groups = ["main"]`. So a package
//!   whose `groups` is exactly `["main"]` is production. Any other group value (a development
//!   group, a custom group, `main` beside another group, an empty or non-array `groups`) and a
//!   package with no `groups` key are unknown.
//!
//! `pnpm-lock.yaml` and `bun.lock` are not read and stay unknown.
//!
//! None of these lockfiles records whether a package runs code when it installs (a source build,
//! a plugin script), so none of them counts as install-checked and a development-only row is
//! scoped but not lowered.

use std::collections::BTreeSet;

use super::{Facts, Fold, Index, Scope};

/// `Index` for an ecosystem that spells names its own way.
fn index(fold: Fold) -> Index {
    Index {
        fold,
        ..Index::default()
    }
}

fn facts(scope: Scope) -> Facts {
    // No install script can be confirmed from these lockfiles.
    Facts {
        scope,
        install_script: false,
        install_checked: false,
    }
}

/// `Pipfile.lock`. Both `default` and `develop` must be objects, or nothing is claimed. A
/// `default` entry is production. Every `develop` entry is unknown because no `develop` entry
/// was seen in a tool-written file. A name in any top-level section other than `_meta`,
/// `default` and `develop` is unknown, even when `default` also lists it.
pub(super) fn pipfile_index(lock: &str) -> Index {
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(lock) else {
        return index(Fold::Python);
    };
    let (Some(default), Some(_develop)) = (
        doc.get("default").and_then(|d| d.as_object()),
        doc.get("develop").and_then(|d| d.as_object()),
    ) else {
        return index(Fold::Python);
    };
    let fold = Fold::Python;
    let extra: BTreeSet<String> = doc
        .as_object()
        .into_iter()
        .flat_map(|top| top.iter())
        .filter(|(key, _)| !matches!(key.as_str(), "_meta" | "default" | "develop"))
        .filter_map(|(_, section)| section.as_object())
        .flat_map(|section| section.keys())
        .map(|name| fold.name(name))
        .collect();
    let mut index = index(fold);
    for (name, entry) in default {
        if extra.contains(&fold.name(name)) {
            continue;
        }
        let version = entry
            .get("version")
            .and_then(|v| v.as_str())
            .and_then(|v| v.strip_prefix("=="))
            .filter(|v| !v.is_empty())
            .map(str::to_string);
        if let Some(version) = version {
            index.add(name, &version, facts(Scope::Production));
        }
    }
    index
}

/// `composer.lock`. No Composer-written lockfile was seen, so the file gives no scope: every
/// entry is unknown (ORCH-TRAINING-CUTOFF-1, fail closed).
pub(super) fn composer_index(_lock: &str) -> Index {
    Index::default()
}

/// The scope a Poetry package's `groups` give: production when `groups` is exactly `["main"]`,
/// the only value seen in a Poetry-written lockfile; any other value or no `groups` key is
/// unknown.
fn poetry_scope(package: &toml::Table) -> Scope {
    let Some(groups) = package.get("groups").and_then(|g| g.as_array()) else {
        return Scope::Unknown;
    };
    let names: Option<Vec<&str>> = groups.iter().map(|g| g.as_str()).collect();
    match names.as_deref() {
        Some(["main"]) => Scope::Production,
        _ => Scope::Unknown,
    }
}

/// `poetry.lock`.
pub(super) fn poetry_index(lock: &str) -> Index {
    let mut index = index(Fold::Python);
    let Ok(doc) = camerata_ai_detect::toml_guard::parse_table(lock) else {
        return index;
    };
    let Some(packages) = doc.get("package").and_then(|p| p.as_array()) else {
        return index;
    };
    for package in packages.iter().filter_map(|p| p.as_table()) {
        let (Some(name), Some(version)) = (
            package.get("name").and_then(|n| n.as_str()),
            package.get("version").and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        index.add(name, version, facts(poetry_scope(package)));
    }
    index
}
