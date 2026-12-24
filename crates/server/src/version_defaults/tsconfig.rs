//! What a TypeScript config says about `strict`, with what it extends.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Written;
use crate::dep_upgrade_groups::read_inside;
use crate::onboard::Finding;

/// How many configs deep `extends` is followed; deeper is not read.
const MAX_DEPTH: usize = 16;

/// The options that `strict` turns on (<https://www.typescriptlang.org/tsconfig#strict>, opened
/// 2026-12-22). One of them set by hand is a decision of the project, whatever the default is.
const STRICT_FAMILY: &[&str] = &[
    "alwaysStrict",
    "noImplicitAny",
    "noImplicitThis",
    "strictBindCallApply",
    "strictBuiltinIteratorReturn",
    "strictFunctionTypes",
    "strictNullChecks",
    "strictPropertyInitialization",
    "useUnknownInCatchVariables",
];

/// What `row`'s place says about `strict`. A row on any other file (a CI workflow without a type
/// check, say) is not about the line and counts as stated.
pub(super) fn strict_written(root: &Path, row: &Finding) -> Written {
    let name = row.path.rsplit('/').next().unwrap_or_default();
    if !(name.starts_with("tsconfig") && name.ends_with(".json")) {
        return Written::Stated;
    }
    let Ok(root_real) = std::fs::canonicalize(root) else {
        return Written::Stated;
    };
    written_in(&root.join(&row.path), &root_real, 0)
}

/// `config` read with the configs it extends. Any `strict` and any option of its family that is
/// off counts as stated, wherever in the chain it is.
fn written_in(config: &Path, root_real: &Path, depth: usize) -> Written {
    if depth > MAX_DEPTH {
        return Written::Unread;
    }
    let Some(parsed) = read_inside(config, root_real)
        .and_then(|text| camerata_checks::extract::resolver::parse_json_with_comments(&text))
    else {
        return Written::Unread;
    };
    if let Some(options) = parsed.get("compilerOptions") {
        let flag = |name: &str| options.get(name).and_then(Value::as_bool);
        if flag("strict").is_some() || STRICT_FAMILY.iter().any(|f| flag(f) == Some(false)) {
            return Written::Stated;
        }
    }
    let bases: Vec<&str> = match parsed.get("extends") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        Some(_) => return Written::Unread,
    };
    let folder = config.parent().unwrap_or(root_real);
    let mut out = Written::Missing;
    for base in bases {
        let from_base = match extended_file(folder, base) {
            Some(file) => written_in(&file, root_real, depth + 1),
            None => Written::Unread,
        };
        match from_base {
            Written::Stated => return Written::Stated,
            Written::Unread => out = Written::Unread,
            Written::Missing => {}
        }
    }
    out
}

/// The file an `extends` entry names: a relative path, as written or with `.json` added. A
/// package is not in the repository, so it is not read.
fn extended_file(folder: &Path, extends: &str) -> Option<PathBuf> {
    if !(extends.starts_with("./") || extends.starts_with("../") || extends == "..") {
        return None;
    }
    let as_written = folder.join(extends);
    if as_written.is_file() {
        return Some(as_written);
    }
    let with_json = folder.join(format!("{extends}.json"));
    with_json.is_file().then_some(with_json)
}
