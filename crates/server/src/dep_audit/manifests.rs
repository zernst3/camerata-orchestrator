//! M12: dependency manifests osv-scanner cannot audit, and files it could not read.
//!
//! osv-scanner reads LOCKFILES (and a few manifests such as `requirements.txt`, `pom.xml` and
//! `go.mod`). A `package.json` or `Cargo.toml` with no lockfile beside or above it declares
//! packages that are never checked, and a successful run said nothing about them. On the success
//! path the run also threw away osv-scanner's stderr, where a lockfile it failed to parse is
//! reported. This module finds both so the coverage note can name them.
//!
//! Deliberately NOT built on `results[].source.path`: osv-scanner leaves a lockfile out of
//! `results` when it holds no vulnerable package, so comparing manifests against `results` would
//! call every clean project unaudited. The check here is on the files themselves.

use std::path::{Path, PathBuf};

use crate::onboard::scope::RepoScope;

/// Directories never walked: dependencies, build output and VCS metadata.
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "vendor",
    "dist",
    "build",
    ".venv",
    "venv",
    "__pycache__",
    ".tox",
    "Pods",
    "bower_components",
];

/// The most entries the walk visits, so a pathological tree cannot stall the scan.
const WALK_ENTRY_LIMIT: usize = 50_000;

/// The most manifests named in the note; the rest are counted.
const NAMED_LIMIT: usize = 15;

/// The most unreadable-file lines quoted from osv-scanner's stderr.
const STDERR_LINES: usize = 5;

/// How a manifest is covered.
struct Rule {
    /// The manifest's file name (or, with a leading `*`, its extension).
    manifest: &'static str,
    /// Lockfile names that cover it.
    locks: &'static [&'static str],
    /// True when a lockfile in an ancestor directory also covers it (a workspace root).
    ancestors: bool,
}

const RULES: &[Rule] = &[
    Rule {
        manifest: "package.json",
        locks: &[
            "package-lock.json",
            "npm-shrinkwrap.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "bun.lock",
            "bun.lockb",
        ],
        ancestors: true,
    },
    Rule {
        manifest: "Cargo.toml",
        locks: &["Cargo.lock"],
        ancestors: true,
    },
    Rule {
        manifest: "pyproject.toml",
        locks: &[
            "poetry.lock",
            "uv.lock",
            "pdm.lock",
            "Pipfile.lock",
            "requirements.txt",
        ],
        ancestors: false,
    },
    Rule {
        manifest: "Pipfile",
        locks: &["Pipfile.lock"],
        ancestors: false,
    },
    Rule {
        manifest: "Gemfile",
        locks: &["Gemfile.lock"],
        ancestors: true,
    },
    Rule {
        manifest: "composer.json",
        locks: &["composer.lock"],
        ancestors: true,
    },
    Rule {
        manifest: "build.gradle",
        locks: &["gradle.lockfile"],
        ancestors: true,
    },
    Rule {
        manifest: "build.gradle.kts",
        locks: &["gradle.lockfile"],
        ancestors: true,
    },
    Rule {
        manifest: "mix.exs",
        locks: &["mix.lock"],
        ancestors: true,
    },
    Rule {
        manifest: "pubspec.yaml",
        locks: &["pubspec.lock"],
        ancestors: true,
    },
    Rule {
        manifest: "*.csproj",
        locks: &["packages.lock.json"],
        ancestors: false,
    },
    Rule {
        manifest: "*.fsproj",
        locks: &["packages.lock.json"],
        ancestors: false,
    },
    Rule {
        manifest: "*.vbproj",
        locks: &["packages.lock.json"],
        ancestors: false,
    },
];

/// Whether `file_name` is a manifest this module covers.
pub(super) fn is_manifest(file_name: &str) -> bool {
    rule_for(file_name).is_some()
}

fn rule_for(file_name: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| match r.manifest.strip_prefix('*') {
        Some(ext) => file_name.ends_with(ext),
        None => file_name == r.manifest,
    })
}

/// True when the manifest declares at least one dependency, so a manifest with nothing in it
/// (a `package.json` holding only `"type": "module"`) is not reported.
fn declares_dependencies(path: &Path, file_name: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        // Unreadable: say so rather than assume it is empty.
        return true;
    };
    match file_name {
        "package.json" => serde_json::from_str::<serde_json::Value>(&text)
            .map(|v| {
                [
                    "dependencies",
                    "devDependencies",
                    "optionalDependencies",
                    "peerDependencies",
                ]
                .iter()
                .any(|k| {
                    v.get(k)
                        .and_then(|d| d.as_object())
                        .is_some_and(|d| !d.is_empty())
                })
            })
            .unwrap_or(true),
        "Cargo.toml" => ["[dependencies", "[dev-dependencies", "[build-dependencies"]
            .iter()
            .any(|h| text.contains(h)),
        // A .NET project with no PackageReference has no NuGet packages to check.
        n if n.ends_with(".csproj") || n.ends_with(".fsproj") || n.ends_with(".vbproj") => {
            text.to_ascii_lowercase().contains("<packagereference")
        }
        "Gemfile" => text
            .lines()
            .any(|l| l.trim_start().starts_with("gem ") || l.trim_start().starts_with("gem(")),
        "pubspec.yaml" => {
            let lines: Vec<&str> = text.lines().collect();
            lines.iter().enumerate().any(|(i, l)| {
                matches!(l.trim_end(), "dependencies:" | "dev_dependencies:")
                    && lines[i + 1..]
                        .iter()
                        .find(|n| !n.trim().is_empty() && !n.trim_start().starts_with('#'))
                        .is_some_and(|n| n.starts_with(' ') || n.starts_with('\t'))
            })
        }
        _ => true,
    }
}

/// Whether a lockfile covers the manifest in `dir`. A lockfile the project's Excluded by
/// agreement list names does not: `excluded_cover` is set instead, so the manifest is named.
fn covered(
    dir: &Path,
    root: &Path,
    rule: &Rule,
    scope: &RepoScope,
    excluded_cover: &mut bool,
) -> bool {
    let mut current = Some(dir);
    while let Some(d) = current {
        for lock in rule.locks.iter().filter(|l| d.join(l).is_file()) {
            let rel = d
                .join(lock)
                .strip_prefix(root)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if scope.excludes(&rel) {
                *excluded_cover = true;
            } else {
                return true;
            }
        }
        if !rule.ancestors || d == root {
            return false;
        }
        current = d.parent();
    }
    false
}

/// File names (beyond the manifests and lockfiles in [`RULES`]) that dependency tools read.
const EXTRA_DEPENDENCY_FILES: &[&str] = &[
    "go.mod",
    "go.sum",
    "requirements.txt",
    "pom.xml",
    "packages.lock.json",
    "gradle.lockfile",
    "buildscript-gradle.lockfile",
    "conan.lock",
    "Package.resolved",
    "Podfile.lock",
    "deno.lock",
    "flake.lock",
];

/// Whether `file_name` is a dependency file: a manifest or a lockfile a dependency tool reads.
/// Broader than [`is_manifest`] on purpose: a name in this set is given to the dependency audit,
/// and a name missing from it would be a lockfile nothing ever reads.
pub(crate) fn is_dependency_file(file_name: &str) -> bool {
    rule_for(file_name).is_some()
        || EXTRA_DEPENDENCY_FILES.contains(&file_name)
        || RULES.iter().any(|r| r.locks.contains(&file_name))
}

/// The file names osv-scanner 1.9.2 (the pinned version) actually parses, reconciled by running
/// the provisioned binary offline on one neutral fixture per candidate name: it reported scanning
/// exactly these (`pom.xml` is recognised as a lockfile but needs the network to resolve, so
/// offline it reports a failed attempt). A manifest such as
/// `package.json` or `Cargo.toml` is not in this set: osv-scanner reads the lockfile beside it,
/// so listing the manifest as "checked" would contradict the note on manifests no lockfile covers.
const OSV_READS: &[&str] = &[
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "Cargo.lock",
    "composer.lock",
    "Gemfile.lock",
    "go.mod",
    "gradle.lockfile",
    "buildscript-gradle.lockfile",
    "mix.lock",
    "Pipfile.lock",
    "poetry.lock",
    "pdm.lock",
    "pubspec.lock",
    "requirements.txt",
    "requirements-dev.txt",
    "pom.xml",
    "packages.lock.json",
    "conan.lock",
];

/// Whether osv-scanner parses a file of this name.
pub(crate) fn is_osv_read_file(file_name: &str) -> bool {
    OSV_READS.contains(&file_name)
}

/// The manifests under `repo_dir` that no lockfile covers, as repo-relative paths in sorted
/// order. Only files the walk can name are reported; a tree walk that hits the entry limit stops
/// there, so the list can undercount but never invents a path.
pub fn unaudited_manifests(repo_dir: &Path, scope: &RepoScope) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut stack: Vec<PathBuf> = vec![repo_dir.to_path_buf()];
    let mut visited = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > WALK_ENTRY_LIMIT {
                return finish(found);
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // A link is never followed or read, whatever it is named or points to.
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(path);
                }
                continue;
            }
            let Some(rule) = rule_for(&name) else {
                continue;
            };
            let rel = path
                .strip_prefix(repo_dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            // A manifest the project's exclusion list names is not read, not even to say it is
            // unaudited.
            if scope.excludes(&rel) {
                continue;
            }
            let mut excluded_cover = false;
            if covered(&dir, repo_dir, rule, scope, &mut excluded_cover)
                || !declares_dependencies(&path, &name)
            {
                continue;
            }
            if excluded_cover {
                found.push(format!("{rel} (its lockfile is excluded by agreement)"));
            } else {
                found.push(rel);
            }
        }
    }
    finish(found)
}

fn finish(mut found: Vec<String>) -> Vec<String> {
    found.sort();
    found.dedup();
    found
}

/// What stands before and after the list of manifests in [`manifests_sentence`].
const MANIFESTS_LIST_LEAD: &str = " (no lockfile): ";
const MANIFESTS_LIST_END: &str = ". osv-scanner reads lockfiles";

/// The sentence for [`crate::dep_audit::MANIFESTS_UNAUDITED`], or `None` when nothing is left
/// out. Names the first [`NAMED_LIMIT`] manifests and counts the rest.
pub fn manifests_sentence(manifests: &[String]) -> Option<String> {
    if manifests.is_empty() {
        return None;
    }
    let named: Vec<&str> = manifests
        .iter()
        .take(NAMED_LIMIT)
        .map(String::as_str)
        .collect();
    let more = manifests.len().saturating_sub(NAMED_LIMIT);
    let mut list = named.join(", ");
    if more > 0 {
        list.push_str(&format!(" and {more} more"));
    }
    Some(format!(
        "{}{MANIFESTS_LIST_LEAD}{list}{MANIFESTS_LIST_END}, so the packages these declare were \
         not checked for known vulnerabilities.",
        crate::dep_audit::MANIFESTS_UNAUDITED
    ))
}

/// The files a stored coverage note names in one of its two lists: the manifests no lockfile covers
/// ([`manifests_sentence`]) and the files that could not be copied
/// (`scan_mirror::not_copied_note`), which always ends the note. The report keeps them only in
/// these sentences. A path with a comma in it comes back in pieces.
pub fn files_named_in(note: &str) -> Vec<&str> {
    let list_after = |lead: &str, end: &str| {
        let (_, rest) = note.split_once(lead)?;
        rest.rsplit_once(end).map(|(list, _)| list)
    };
    let without_the_rest = |list: &'_ str| {
        let named = list
            .strip_suffix(" more")
            .and_then(|l| l.rsplit_once(" and "));
        named
            .filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            .map_or(list.len(), |(named, _)| named.len())
    };
    [
        list_after(MANIFESTS_LIST_LEAD, MANIFESTS_LIST_END),
        list_after(crate::scan_mirror::NOT_COPIED_LIST_LEAD, "."),
    ]
    .into_iter()
    .flatten()
    .flat_map(|list| list[..without_the_rest(list)].split(", "))
    .collect()
}

/// The prefixes osv-scanner puts on a stderr line that reports a problem reading a file. A line
/// is quoted only when it STARTS with one of these, so a progress line that merely contains the
/// word "error" (a path such as `error-handling/package-lock.json`) is not mistaken for one.
const ERROR_PREFIXES: &[&str] = &[
    "Error during extraction",
    "Error:",
    "Error ",
    "error:",
    "ERROR",
    "Failed to ",
    "failed to ",
];

/// Remove every local filesystem path from `text`. The clone directory (as given and as
/// canonicalised, since `/tmp` may resolve to `/private/tmp`) becomes `.`, so a path inside it
/// reads as a repository-relative one; any other absolute path (the tooling directory, a home
/// directory, a Windows drive path) is cut down to its file name. URLs and relative paths are
/// left alone.
pub fn scrub_local_paths(text: &str, repo_dir: &Path) -> String {
    let mut roots: Vec<String> = vec![repo_dir.to_string_lossy().into_owned()];
    if let Ok(canonical) = std::fs::canonicalize(repo_dir) {
        roots.push(canonical.to_string_lossy().into_owned());
    }
    roots.retain(|r| r.len() > 1);
    roots.sort_by_key(|r| std::cmp::Reverse(r.len()));
    roots.dedup();
    let mut out = text.to_string();
    for root in &roots {
        out = out
            .replace(&format!("{root}/"), "./")
            .replace(root.as_str(), ".");
    }
    out.split_inclusive(char::is_whitespace)
        .map(scrub_token)
        .collect()
}

/// Cut the absolute path inside one whitespace-delimited token down to its file name.
fn scrub_token(token: &str) -> String {
    const OPENERS: &str = "(\"'=[<";
    const CLOSERS: &str = ")]\"',;:.>";
    let trailing_ws = token.len() - token.trim_end().len();
    let (body, ws) = token.split_at(token.len() - trailing_ws);
    let bytes: Vec<char> = body.chars().collect();
    let mut start = None;
    for (i, c) in bytes.iter().enumerate() {
        let after_opener = i == 0 || OPENERS.contains(bytes[i - 1]);
        if !after_opener {
            continue;
        }
        let unix = *c == '/' && bytes.get(i + 1) != Some(&'/');
        let windows = c.is_ascii_alphabetic()
            && bytes.get(i + 1) == Some(&':')
            && matches!(bytes.get(i + 2), Some('\\') | Some('/'));
        if unix || windows {
            start = Some(i);
            break;
        }
    }
    let Some(start) = start else {
        return token.to_string();
    };
    let rest: String = bytes[start..].iter().collect();
    let trimmed = rest.trim_end_matches(|c| CLOSERS.contains(c));
    let tail = &rest[trimmed.len()..];
    let name = trimmed
        .rsplit(['/', '\\'])
        .find(|p| !p.is_empty())
        .unwrap_or("path");
    let head: String = bytes[..start].iter().collect();
    format!("{head}{name}{tail}{ws}")
}

/// The sentence for [`crate::dep_audit::UNREAD_FILES`]; `None` when stderr
/// holds no such line. A lockfile osv-scanner failed to parse was not audited, and a clean exit
/// code does not say so.
pub fn unread_files_sentence(stderr: &str, repo_dir: &Path) -> Option<String> {
    let lines: Vec<String> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| ERROR_PREFIXES.iter().any(|p| l.starts_with(p)))
        .take(STDERR_LINES)
        .map(|l| {
            let scrubbed = scrub_local_paths(l, repo_dir);
            scrubbed.chars().take(200).collect::<String>()
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    // The lines are osv-scanner's own words: the operator log has them, the note does not.
    tracing::warn!(
        lines = %lines.join(" | "),
        "osv-scanner reported problems reading some files"
    );
    Some(format!(
        "{}: osv-scanner reported problems reading some files, so they may not have been \
         checked.",
        crate::dep_audit::UNREAD_FILES,
    ))
}

/// The coverage message for a SUCCESSFUL run: the unaudited-manifests sentence and the
/// unread-files sentence joined, or `None` when the run left nothing unchecked.
pub fn success_gap_message(
    manifests_sentence: Option<String>,
    stderr: &str,
    repo_dir: &Path,
) -> Option<String> {
    let parts: Vec<String> = manifests_sentence
        .into_iter()
        .chain(unread_files_sentence(stderr, repo_dir))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

#[cfg(test)]
mod tests {
    /// The list osv-scanner 1.9.2 reported scanning, no more: a name it ignores is never listed
    /// as checked.
    #[test]
    fn only_the_names_osv_scanner_parses_are_listed_as_checked() {
        for parsed in [
            "package-lock.json",
            "requirements-dev.txt",
            "pdm.lock",
            "go.mod",
            "pom.xml",
        ] {
            assert!(is_osv_read_file(parsed), "{parsed}");
        }
        for ignored in [
            "Podfile.lock",
            "Package.resolved",
            "uv.lock",
            "deno.lock",
            "bun.lock",
            "go.sum",
            "npm-shrinkwrap.json",
            "package.json",
            "Cargo.toml",
            "pyproject.toml",
        ] {
            assert!(!is_osv_read_file(ignored), "{ignored}");
        }
    }

    use super::*;

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    const DEPS: &str = r#"{"dependencies":{"left-pad":"1.0.0"}}"#;

    #[test]
    fn a_package_json_with_no_lockfile_is_reported_and_one_with_a_lockfile_is_not() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "package.json", DEPS);
        assert_eq!(
            unaudited_manifests(dir.path(), &RepoScope::none()),
            ["package.json"]
        );
        write(dir.path(), "package-lock.json", "{}");
        assert!(unaudited_manifests(dir.path(), &RepoScope::none()).is_empty());
    }

    /// A manifest that is a symbolic link is neither read nor reported: the link can point at
    /// a file outside the repository.
    #[cfg(unix)]
    #[test]
    fn a_symlinked_manifest_is_not_read_or_reported() {
        let outside = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        write(outside.path(), "acme-package.json", DEPS);
        std::os::unix::fs::symlink(
            outside.path().join("acme-package.json"),
            dir.path().join("package.json"),
        )
        .unwrap();
        assert!(unaudited_manifests(dir.path(), &RepoScope::none()).is_empty());
    }

    /// A link named like a manifest is never read: its target is not opened through it.
    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_named_like_a_manifest_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "real/package.json", DEPS);
        std::fs::create_dir_all(dir.path().join("linked")).unwrap();
        std::os::unix::fs::symlink(
            dir.path().join("real/package.json"),
            dir.path().join("linked/package.json"),
        )
        .unwrap();
        assert_eq!(
            unaudited_manifests(dir.path(), &RepoScope::none()),
            ["real/package.json"]
        );
    }

    #[test]
    fn a_workspace_member_is_covered_by_the_root_lockfile() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Cargo.lock", "");
        write(
            dir.path(),
            "crates/a/Cargo.toml",
            "[package]\nname=\"a\"\n[dependencies]\nserde=\"1\"\n",
        );
        assert!(unaudited_manifests(dir.path(), &RepoScope::none()).is_empty());
        let lone = tempfile::tempdir().unwrap();
        write(
            lone.path(),
            "crates/a/Cargo.toml",
            "[package]\nname=\"a\"\n[dependencies]\nserde=\"1\"\n",
        );
        assert_eq!(
            unaudited_manifests(lone.path(), &RepoScope::none()),
            ["crates/a/Cargo.toml"]
        );
    }

    #[test]
    fn dependency_folders_and_empty_manifests_are_not_reported() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "node_modules/x/package.json", DEPS);
        write(dir.path(), "target/y/Cargo.toml", "[dependencies]\n");
        write(dir.path(), "package.json", r#"{"type":"module"}"#);
        write(dir.path(), "tools/Cargo.toml", "[package]\nname=\"t\"\n");
        assert!(unaudited_manifests(dir.path(), &RepoScope::none()).is_empty());
    }

    #[test]
    fn a_dotnet_project_needs_its_own_lock_file() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "src/App/App.csproj",
            "<Project><ItemGroup><PackageReference Include=\"X\"/></ItemGroup></Project>",
        );
        write(dir.path(), "packages.lock.json", "{}");
        assert_eq!(
            unaudited_manifests(dir.path(), &RepoScope::none()),
            ["src/App/App.csproj"]
        );
        write(dir.path(), "src/App/packages.lock.json", "{}");
        assert!(unaudited_manifests(dir.path(), &RepoScope::none()).is_empty());
    }

    #[test]
    fn the_sentence_names_the_first_fifteen_and_counts_the_rest() {
        let many: Vec<String> = (0..20).map(|i| format!("p{i:02}/package.json")).collect();
        let s = manifests_sentence(&many).unwrap();
        assert!(s.starts_with("Dependency manifests not audited (no lockfile): p00/package.json"));
        assert!(s.contains("p14/package.json and 5 more."), "{s}");
        assert!(!s.contains("p15/package.json"));
        assert!(manifests_sentence(&[]).is_none());
    }

    #[test]
    fn stderr_problems_make_a_sentence_that_quotes_none_of_them() {
        let stderr = "Scanned /tmp/clone/package-lock.json file and found 3 packages\n\
                      Error during extraction: could not parse /tmp/clone/yarn.lock\n";
        let s = unread_files_sentence(stderr, Path::new("/tmp/clone")).unwrap();
        assert!(s.starts_with("Dependency files not read:"), "{s}");
        assert!(s.contains("problems reading some files"), "{s}");
        assert!(!s.contains("yarn.lock"), "{s}");
        assert!(!s.contains("/tmp/clone"), "{s}");
        assert!(!s.contains("found 3 packages"), "{s}");
        assert!(unread_files_sentence("Scanned a file\n", Path::new("/x")).is_none());
    }

    #[test]
    fn a_project_that_declares_nothing_is_not_called_unchecked() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "a/A.csproj",
            "<Project Sdk=\"x\"><PropertyGroup/></Project>",
        );
        write(dir.path(), "b/Gemfile", "source 'https://rubygems.org'\n");
        write(dir.path(), "c/pubspec.yaml", "name: c\nversion: 1.0.0\n");
        assert!(unaudited_manifests(dir.path(), &RepoScope::none()).is_empty());

        write(
            dir.path(),
            "a/A.csproj",
            "<Project><ItemGroup><PackageReference Include=\"X\" Version=\"1\"/></ItemGroup></Project>",
        );
        write(dir.path(), "b/Gemfile", "source 'x'\ngem 'rails'\n");
        write(
            dir.path(),
            "c/pubspec.yaml",
            "name: c\ndependencies:\n  http: ^1.0.0\n",
        );
        assert_eq!(
            unaudited_manifests(dir.path(), &RepoScope::none()),
            ["a/A.csproj", "b/Gemfile", "c/pubspec.yaml"]
        );
    }

    #[test]
    fn a_clean_successful_run_has_no_gap_message_and_a_gappy_one_is_not_clean() {
        assert_eq!(
            success_gap_message(None, "Scanned a file\n", Path::new("/x")),
            None
        );
        let message = success_gap_message(
            manifests_sentence(&["package.json".to_string()]),
            "error: bad lock\n",
            Path::new("/x"),
        )
        .unwrap();
        let note = crate::onboard::CoverageNote {
            tool_failed: false,
            repo: None,
            tool: "osv-scanner".to_string(),
            message,
        };
        // osv-scanner ran (so KEV and EPSS enrichment still runs) but the check is not complete.
        assert!(crate::dep_audit::note_means_scanned(&note));
        assert!(!crate::dep_audit::note_proves_clean(&note));
        assert!(note.message.contains("package.json"));
        // The tool's own words go to the operator log, never into the stored note.
        assert!(!note.message.contains("error: bad lock"));
    }

    /// Item 31: a manifest the project's exclusion list names is not read, so it is not named as
    /// unaudited either.
    #[test]
    fn an_excluded_manifest_is_not_named_as_unaudited() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("seeds")).unwrap();
        std::fs::write(
            dir.path().join("seeds/package.json"),
            r#"{"dependencies":{"left-pad":"1.3.0"}}"#,
        )
        .unwrap();
        assert_eq!(
            unaudited_manifests(dir.path(), &RepoScope::none()),
            ["seeds/package.json"]
        );
        let scope = crate::onboard::scope::ScanScope::from_patterns(&["app/seeds/**".to_string()])
            .unwrap()
            .for_repo("acme/app");
        assert!(unaudited_manifests(dir.path(), &scope).is_empty());
    }

    /// Round 1 item 4: a manifest whose only lockfile is excluded by agreement is not covered by
    /// it: it is named, with the reason.
    #[test]
    fn a_manifest_whose_only_lockfile_is_excluded_is_not_counted_as_covered() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("web")).unwrap();
        std::fs::write(
            dir.path().join("web/package.json"),
            r#"{"dependencies":{"a":"1"}}"#,
        )
        .unwrap();
        std::fs::write(dir.path().join("web/package-lock.json"), "{}").unwrap();
        assert!(unaudited_manifests(dir.path(), &RepoScope::none()).is_empty());
        let scope = crate::onboard::scope::ScanScope::from_patterns(&[
            "app/web/package-lock.json".to_string()
        ])
        .unwrap()
        .for_repo("acme/app");
        assert_eq!(
            unaudited_manifests(dir.path(), &scope),
            ["web/package.json (its lockfile is excluded by agreement)"]
        );
    }

    /// The files a note names are read back from it as they were put in.
    #[test]
    fn a_note_gives_back_the_files_it_names() {
        let few: Vec<String> = ["web/package.json", "week 3. a/package.json"]
            .map(str::to_string)
            .to_vec();
        let many: Vec<String> = (0..NAMED_LIMIT + 3)
            .map(|i| format!("app {i}/package.json"))
            .collect();
        let copy_note = |files: &[String]| {
            crate::scan_mirror::not_copied_note("acme/app", "osv-scanner", files)
                .unwrap()
                .message
        };
        let manifests = manifests_sentence(&few).unwrap();
        assert_eq!(files_named_in(&manifests), few);
        assert_eq!(
            files_named_in(&manifests_sentence(&many).unwrap()),
            many[..NAMED_LIMIT]
        );
        assert_eq!(files_named_in(&copy_note(&few)), few);
        assert_eq!(files_named_in(&copy_note(&many)), many[..10]);
        let both = format!("{manifests} {}", copy_note(&few[..1]));
        assert_eq!(files_named_in(&both), [&few[0], &few[1], &few[0]]);
        assert!(files_named_in("The audit did not run: no network.").is_empty());
    }
}
