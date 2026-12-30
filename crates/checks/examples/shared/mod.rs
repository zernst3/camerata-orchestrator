//! Both examples walk the same way. Keep the original message counter's file set and gap texts.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

use camerata_checks::ends_files::{holds_data, may_name_something, LONG_LINE, START, TOO_LARGE};
use camerata_checks::extract::paths::is_test_path;

#[derive(Default)]
pub struct Folder {
    pub name: String,
    pub files: Vec<(String, String)>,
    pub not_given: Vec<(String, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Messages,
    Inspection,
}

pub fn read(name: &str, selection: Selection) -> io::Result<Folder> {
    let root = Path::new(name);
    let mut folder = Folder {
        name: name.to_string(),
        ..Folder::default()
    };
    let mut links = Vec::new();
    let result = walk(root, "", selection, &mut folder, &mut links);
    if selection == Selection::Inspection {
        result?;
        record_links(root, &mut folder, links);
    }
    folder.files.sort();
    folder.not_given.sort();
    Ok(folder)
}

fn walk(
    dir: &Path,
    prefix: &str,
    selection: Selection,
    folder: &mut Folder,
    links: &mut Vec<String>,
) -> io::Result<()> {
    let inspection = selection == Selection::Inspection;
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        match entry {
            Ok(entry) => entries.push(entry),
            Err(error) if inspection => return Err(error),
            Err(_) => continue,
        }
    }
    // The same files must win the file limit on every run.
    if inspection {
        entries.sort_by_cached_key(fs::DirEntry::file_name);
    }
    for entry in entries {
        let name = entry.file_name();
        let path = format!("{prefix}{}", name.to_string_lossy());
        if inspection && name.to_str().is_none() {
            missing(folder, path, "its name cannot be read");
            continue;
        }
        let name = name.to_string_lossy();
        if inspection && noise(&name) {
            continue;
        }
        // file_type does not follow a link. Its target might be outside the folder.
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(_) => {
                if inspection {
                    missing(folder, path, "its type cannot be read");
                }
                continue;
            }
        };
        if kind.is_dir() {
            if matches!(name.as_ref(), ".git" | "node_modules") {
                continue;
            }
            if walk(&entry.path(), &format!("{path}/"), selection, folder, links).is_err()
                && inspection
            {
                missing(folder, path, "the folder cannot be read");
            }
        } else if kind.is_symlink() && inspection {
            links.push(path);
        } else if kind.is_file() && (!inspection || keep_file(&path)) {
            read_file(entry, path, selection, folder);
        }
    }
    Ok(())
}

fn read_file(entry: fs::DirEntry, path: String, selection: Selection, folder: &mut Folder) {
    let inspection = selection == Selection::Inspection;
    let limit = if inspection { 1024 * 1024 } else { 1_000_000 };
    let too_large = entry.metadata().is_ok_and(|m| m.len() > limit);
    let why = if too_large {
        if inspection && starts_like_data(&entry, &path) {
            return;
        } else if inspection {
            TOO_LARGE
        } else {
            "the file is too large"
        }
    } else if inspection && folder.files.len() >= 20_000 {
        "over the limit on the number of files"
    } else {
        match fs::read_to_string(entry.path()) {
            Ok(text) if inspection && holds_data(&path, text.as_bytes()) => return,
            Ok(text) if inspection && text.contains('\0') => "it could not be read as text",
            Ok(text) if inspection && text.lines().any(|line| line.len() > 99_984) => LONG_LINE,
            Ok(text) => {
                folder.files.push((path, text));
                return;
            }
            Err(_) if inspection && starts_like_data(&entry, &path) => return,
            Err(_) if inspection => "it could not be read as text",
            Err(_) => "the file can't be read",
        }
    };
    if inspection {
        missing(folder, path, why);
    } else if [
        ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".vue", ".svelte",
    ]
    .iter()
    .any(|end| path.ends_with(end))
    {
        folder.not_given.push((path, why.to_string()));
    }
}

fn starts_like_data(entry: &fs::DirEntry, path: &str) -> bool {
    let mut start = Vec::new();
    let read = fs::File::open(entry.path()).and_then(|f| f.take(START).read_to_end(&mut start));
    read.is_ok() && holds_data(path, &start)
}

fn missing(folder: &mut Folder, path: String, why: &str) {
    if may_name_something(&path) {
        folder.not_given.push((path, why.to_string()));
    }
}

// A link to something already read or named hides no additional end.
fn record_links(root: &Path, folder: &mut Folder, links: Vec<String>) {
    if links.is_empty() {
        return;
    }
    let top = root.canonicalize().ok();
    let mut known = BTreeSet::new();
    for (path, _) in folder.files.iter().chain(&folder.not_given) {
        known.extend(Path::new(path).ancestors().map(Path::to_path_buf));
    }
    for link in links {
        let target = root.join(&link).canonicalize().ok();
        let inside = target
            .as_ref()
            .and_then(|t| t.strip_prefix(top.as_ref()?).ok());
        if !inside.is_some_and(|path| known.contains(path)) {
            missing(folder, link, "links are not followed");
        }
    }
}

pub(crate) fn keep_file(path: &str) -> bool {
    // The inspection also hands over its ordinary text. A comment or README can
    // turn a missing message into a question for a person.
    let name = path.rsplit_once('/').map_or(path, |(_, name)| name);
    let lower = name.to_ascii_lowercase();
    let suffix = lower.rsplit_once('.').map_or("", |(_, ext)| ext);
    match suffix {
        "bin" | "exe" | "dll" | "so" | "dylib" | "class" | "pyc" | "wasm" | "sqlite"
        | "sqlite3" => false,
        "md" | "mdx" | "txt" | "css" | "scss" | "less" => true,
        // A workflow may be called `tests.yml`, and a value for a test is told from one for the app.
        _ => lower == "readme" || may_name_something(path) || is_test_path(path),
    }
}

fn noise(name: &str) -> bool {
    // Keep generated source. A sender or a handler may live there.
    const SKIP: &[&str] = &[
        ".git",
        "node_modules",
        "bower_components",
        "jspm_packages",
        ".yarn",
        ".pnpm-store",
        ".svn",
        ".hg",
        "target",
        "dist",
        "build",
        "out",
        "obj",
        ".next",
        ".nuxt",
        ".svelte-kit",
        ".angular",
        ".expo",
        ".docusaurus",
        "storybook-static",
        ".turbo",
        ".cache",
        ".parcel-cache",
        ".serverless",
        "coverage",
        ".nyc_output",
        "vendor",
        "Pods",
        "DerivedData",
        ".dart_tool",
        ".firebase",
        ".venv",
        "venv",
        "__pycache__",
        ".pytest_cache",
        ".mypy_cache",
        ".tox",
        ".gradle",
        ".terraform",
        ".terragrunt-cache",
        ".idea",
        ".vscode",
        "__snapshots__",
        "node_modules.bin",
        "package-lock.json",
        "npm-shrinkwrap.json",
        "pnpm-lock.yaml",
        "packages.lock.json",
        "go.sum",
    ];
    name.starts_with(".camerata-")
        || SKIP.contains(&name)
        || [".lock", ".bundle.js", ".min.js", ".min.css", ".map"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}
