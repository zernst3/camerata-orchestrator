//! The scope of a package in a `poetry.lock` and a `Pipfile.lock` (#1346).
//!
//! Read from files the tools themselves wrote (`tests/fixtures/dep_scope/README.md`). Both write
//! a transitive package under every group that needs it, so no graph is walked. Only the group a
//! tool uses for development (`dev`, `develop`) proves development. A group or category the
//! project named itself (`docs`, `worker`) may well run in production, and the lockfile does not
//! say, so a package only such a group needs is unknown.
//!
//! Neither lockfile says whether a package runs code when it is installed (a source distribution
//! does), so neither confirms there is no install script.

use super::{Facts, Index, Scope};

fn facts(scope: Scope) -> Facts {
    Facts {
        scope,
        install_script: false,
        install_checked: false,
    }
}

/// `poetry.lock` of lock version 2.1: each `[[package]]` lists the dependency `groups` that need
/// it, `main` for what the project ships. The writer is `src/poetry/packages/locker.py` of
/// <https://files.pythonhosted.org/packages/50/49/04996ab642335863f7feb74fb81ddcaf633f6168d00dc0bc27da46bed539/poetry-2.4.3.tar.gz>.
/// Another lock version is not read: 2.0 and before have no `groups`.
pub(super) fn poetry_index(lock: &str) -> Option<Index> {
    let doc = camerata_ai_detect::toml_guard::parse_table(lock).ok()?;
    if doc.get("metadata")?.get("lock-version")?.as_str()? != "2.1" {
        return None;
    }
    let mut index = Index::default();
    for package in doc.get("package")?.as_array()? {
        let text = |key: &str| package.get(key).and_then(|v| v.as_str());
        let scope = package
            .get("groups")
            .and_then(|g| g.as_array())
            .into_iter()
            .flatten()
            .map(|group| match group.as_str() {
                Some("main") => Scope::Production,
                Some("dev") => Scope::Development,
                _ => Scope::Unknown,
            })
            .reduce(Scope::merge)
            .unwrap_or(Scope::Unknown);
        index.add(text("name")?, text("version")?, facts(scope));
    }
    Some(index)
}

/// `Pipfile.lock` of Pipfile specification 6: `default` holds what ships, `develop` the
/// development packages and any other section a package category of the project's own. The
/// category names are read in `pipenv/utils/pipfile.py` of
/// <https://files.pythonhosted.org/packages/30/f5/512284ee3ba554f0cfb680934a3e67114143125ba732278401bade6882dd/pipenv-2026.14.3.tar.gz>.
pub(super) fn pipenv_index(lock: &str) -> Option<Index> {
    let doc: serde_json::Value = serde_json::from_str(lock).ok()?;
    let sections = doc.as_object()?;
    if sections.get("_meta")?.get("pipfile-spec")?.as_u64()? != 6 {
        return None;
    }
    let mut index = Index::default();
    for (section, packages) in sections.iter().filter(|(name, _)| *name != "_meta") {
        let scope = match section.as_str() {
            "default" => Scope::Production,
            "develop" => Scope::Development,
            _ => Scope::Unknown,
        };
        for (name, package) in packages.as_object()? {
            // A package from a repository or a folder has no version, so no advisory names one.
            let version = package
                .get("version")
                .and_then(|v| v.as_str())
                .and_then(|v| v.strip_prefix("=="));
            if let Some(version) = version {
                index.add(name, version, facts(scope));
            }
        }
    }
    Some(index)
}
