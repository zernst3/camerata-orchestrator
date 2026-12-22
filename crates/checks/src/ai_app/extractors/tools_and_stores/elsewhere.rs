//! Whether another file reaches a name this file declares: an exported JavaScript value, or a
//! Python module-level name (importable with no keyword).
//!
//! The extractor never follows an import into another file (the rule of #458). It still has to
//! know when another file may use a store handle or a model object, because then what that file
//! does with it (a write, a tool binding) is not in this file, and the answer here is not the
//! whole answer. The check leans to "yes": a name imported from a module of the same file name
//! (`stores.collection`, `from app.stores import collection`, `import { index } from
//! "@/lib/pinecone"`) counts, whichever folder that module is in.

use crate::extract::{ecma, ecma_walk::dialect_for, python, ImportKind};
use crate::model_calls::skipped;

/// The other file that imports `name` from the module at `path`, when one does.
pub(super) fn importer(files: &[(String, String)], path: &str, name: &str) -> Option<String> {
    let stem = module_stem(path)?;
    let python_file = path.ends_with(".py");
    files
        .iter()
        .filter(|(other, _)| other != path && !skipped(other))
        .find(|(other, source)| {
            // An import names the module and the name, or everything (`*`). Most files do not, and
            // are not parsed.
            if !source.contains(&stem) || !(source.contains(name) || source.contains('*')) {
                return false;
            }
            if python_file {
                other.ends_with(".py") && python_imports(source, &stem, name)
            } else {
                dialect_for(other).is_some_and(|d| ecma_imports(d, source, &stem, name))
            }
        })
        .map(|(other, _)| other.clone())
}

/// The name other files import the module by: the file name without its extension, or the
/// folder's name for an `index` or `__init__` file.
fn module_stem(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = path.split('/').collect();
    let file = parts.pop()?;
    let stem = file.split('.').next().unwrap_or(file);
    if matches!(stem, "index" | "__init__") {
        return parts.pop().map(str::to_string);
    }
    Some(stem.to_string())
}

fn last_segment(specifier: &str, separator: char) -> &str {
    let trimmed = specifier.trim_end_matches(separator);
    let last = trimmed.rsplit(separator).next().unwrap_or(trimmed);
    last.split('.').next().unwrap_or(last)
}

fn python_imports(source: &str, stem: &str, name: &str) -> bool {
    let qualified = format!("{stem}.{name}");
    python::imports(source).iter().any(|import| {
        let module_is_stem = last_segment(&import.specifier, '.') == stem
            || import.specifier.trim_start_matches('.') == stem;
        (module_is_stem && import.names.iter().any(|n| n == name || n == "*"))
            || ((module_is_stem || import.names.iter().any(|n| n == stem))
                && source.contains(&qualified))
    })
}

fn ecma_imports(dialect: ecma::EcmaDialect, source: &str, stem: &str, name: &str) -> bool {
    let member = format!(".{name}");
    ecma::imports(dialect, source).iter().any(|import| {
        if last_segment(&import.specifier, '/') != stem {
            return false;
        }
        match import.kind {
            ImportKind::Named | ImportKind::ReExport => {
                import.names.iter().any(|n| n == name || n == "*")
                    || (import.names.is_empty() && source.contains(&member))
            }
            ImportKind::Namespace | ImportKind::Default | ImportKind::Dynamic => {
                source.contains(&member)
            }
            ImportKind::SideEffect => false,
        }
    })
}
