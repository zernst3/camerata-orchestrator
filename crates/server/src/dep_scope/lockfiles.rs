//! Scope from the lockfiles that record a group for each package: `Pipfile.lock`,
//! `composer.lock` and `poetry.lock` (a follow-up to #692).
//!
//! None of the three has a tree to walk: the file says which group a package was locked for, and
//! a package listed in a production group and a development group is production (the merge rule
//! of [`Scope`]). Every shape the file does not show plainly is unknown, never development:
//! development is read only from what the file proves.
//!
//! Sources. This run had no network, so the formats were checked against files written by the
//! tools themselves and not against their web docs:
//!
//! * `Pipfile.lock` (Pipenv): JSON with a `default` and a `develop` object, each `name -> entry`
//!   with `"version": "==x.y.z"` for a pinned package, as written in a lockfile shipped in the
//!   `cisco.meraki` Ansible collection (`develop` is `{}` when there is no dev package).
//! * `composer.lock` (Composer): JSON with a `packages` and a `packages-dev` array of
//!   `{ "name", "version" }`, as written by `composer update` (version 2.x) for a path package
//!   required once under `require` and once under `require-dev`. The file's own `_readme` points
//!   to <https://getcomposer.org/doc/01-basic-usage.md#installing-dependencies>.
//! * `poetry.lock` (Poetry): TOML `[[package]]` tables. Poetry 2.x writes `groups = ["main"]` in
//!   each, as seen in a lockfile written by Poetry 2.2.1 (`lock-version = "2.1"`). A lockfile
//!   without a `groups` key (an older Poetry) gives no scope.
//!
//! None of these lockfiles records whether a package runs code when it installs (a source build,
//! a plugin script), so none of them counts as install-checked and a development-only row is
//! scoped but not lowered.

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

/// `(name, version)` of one entry; the version is `None` when the entry does not pin one.
type Entry<'a> = (&'a str, Option<String>);

/// A group of locked packages, and the scope the file gives all of them.
struct Group<'a> {
    scope: Scope,
    entries: Vec<Entry<'a>>,
}

/// Index the groups: production first, so a development entry sharing a name with a production
/// entry whose version is not pinned (a git or path source) is unknown, not development.
fn from_groups(fold: Fold, groups: &[Group<'_>]) -> Index {
    let mut index = index(fold);
    let unpinned_production: Vec<String> = groups
        .iter()
        .filter(|g| g.scope == Scope::Production)
        .flat_map(|g| g.entries.iter())
        .filter(|(_, v)| v.is_none())
        .map(|(n, _)| fold.name(n))
        .collect();
    for group in groups {
        for (name, version) in &group.entries {
            let Some(version) = version else { continue };
            let scope = if group.scope == Scope::Development
                && unpinned_production.contains(&fold.name(name))
            {
                Scope::Unknown
            } else {
                group.scope
            };
            index.add(name, version, facts(scope));
        }
    }
    index
}

/// `Pipfile.lock`. Both `default` and `develop` must be objects, or nothing is claimed.
pub(super) fn pipfile_index(lock: &str) -> Index {
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(lock) else {
        return index(Fold::Python);
    };
    let (Some(default), Some(develop)) = (
        doc.get("default").and_then(|d| d.as_object()),
        doc.get("develop").and_then(|d| d.as_object()),
    ) else {
        return index(Fold::Python);
    };
    fn entries(section: &serde_json::Map<String, serde_json::Value>) -> Vec<Entry<'_>> {
        section
            .iter()
            .map(|(name, entry)| {
                let version = entry
                    .get("version")
                    .and_then(|v| v.as_str())
                    .and_then(|v| v.strip_prefix("=="))
                    .filter(|v| !v.is_empty())
                    .map(str::to_string);
                (name.as_str(), version)
            })
            .collect()
    }
    from_groups(
        Fold::Python,
        &[
            Group {
                scope: Scope::Production,
                entries: entries(default),
            },
            Group {
                scope: Scope::Development,
                entries: entries(develop),
            },
        ],
    )
}

/// `composer.lock`. Both `packages` and `packages-dev` must be arrays, or nothing is claimed.
pub(super) fn composer_index(lock: &str) -> Index {
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(lock) else {
        return index(Fold::Composer);
    };
    let (Some(packages), Some(dev)) = (
        doc.get("packages").and_then(|d| d.as_array()),
        doc.get("packages-dev").and_then(|d| d.as_array()),
    ) else {
        return index(Fold::Composer);
    };
    fn entries(list: &[serde_json::Value]) -> Vec<Entry<'_>> {
        list.iter()
            .filter_map(|p| {
                let name = p.get("name").and_then(|n| n.as_str())?;
                let version = p
                    .get("version")
                    .and_then(|v| v.as_str())
                    .filter(|v| !v.is_empty())
                    .map(str::to_string);
                Some((name, version))
            })
            .collect()
    }
    from_groups(
        Fold::Composer,
        &[
            Group {
                scope: Scope::Production,
                entries: entries(packages),
            },
            Group {
                scope: Scope::Development,
                entries: entries(dev),
            },
        ],
    )
}

/// The scope a Poetry package's `groups` give: production when `main` is among them, development
/// when `dev` is the only group, otherwise unknown (a custom group may be installed when the
/// project is deployed, and a package with no `groups` was locked by a Poetry that did not say).
fn poetry_scope(package: &toml::Table) -> Scope {
    let Some(groups) = package.get("groups").and_then(|g| g.as_array()) else {
        return Scope::Unknown;
    };
    let names: Option<Vec<&str>> = groups.iter().map(|g| g.as_str()).collect();
    match names {
        Some(names) if names.contains(&"main") => Scope::Production,
        Some(names) if !names.is_empty() && names.iter().all(|g| *g == "dev") => Scope::Development,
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
