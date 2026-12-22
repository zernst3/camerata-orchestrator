//! Code that is not used: a file no other file imports and no framework loads. A call in it makes
//! no problem, because ARCH-DEAD-CODE-1 reports the file.

use std::collections::HashSet;

use crate::client_server::syntax::{FileId, Program};
use crate::dead_code_checker::conventions::Conventions;
use crate::dead_code_checker::manifests::Packages;

/// The files nothing uses, as far as the code shows it.
pub(super) fn files(program: &Program<'_>, files: &[(String, String)]) -> HashSet<String> {
    let packages = Packages::load(files);
    let conventions = Conventions::new(files, &packages);
    let imported: HashSet<FileId> = program
        .files()
        .flat_map(|(file, module)| {
            module
                .specifiers()
                .into_iter()
                .filter_map(move |s| program.import(file, s).filter(|to| *to != file))
        })
        .collect();
    // Pages and settings that name a file: `<script src="/src/start.tsx">`, `"dev": "tsx run.ts"`.
    let named: HashSet<&str> = files
        .iter()
        .filter(|(path, _)| {
            let name = path.rsplit('/').next().unwrap_or(path);
            let ending = name.rsplit('.').next().unwrap_or(name);
            matches!(ending, "html" | "yml" | "yaml" | "toml")
                || name == "package.json"
                || name.contains("Dockerfile")
        })
        .flat_map(|(_, text)| text.split(|c: char| c.is_whitespace() || "\"'/=<>,;".contains(c)))
        .collect();
    program
        .files()
        .filter(|(file, _)| !imported.contains(file))
        .map(|(file, _)| program.path(file))
        .filter(|path| {
            let name = path.rsplit('/').next().unwrap_or(path);
            let stem = name.split('.').next().unwrap_or(name);
            // Where a program starts, by its usual name.
            let starts = matches!(
                stem.to_ascii_lowercase().as_str(),
                "index" | "main" | "app" | "server" | "client" | "entry" | "_app"
            );
            let is_shared = packages
                .nearest(path)
                .is_some_and(|p| p.declares_entry_points());
            !starts
                && !is_shared
                && !name.contains(".config.")
                && !conventions.framework_loads(path)
                && !named.contains(name)
        })
        .map(str::to_string)
        .collect()
}
