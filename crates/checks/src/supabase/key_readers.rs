//! Whether only server files read a variable with a public prefix. `SUPABASE-KEY-SERVICE-ROLE-CLIENT-1`
//! gives such a name less weight: nothing has leaked yet. Everything that is not certain counts as a
//! browser file.

const SOURCES: &[&str] = &[
    ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts", ".vue", ".svelte", ".astro",
    ".html",
];

/// Objects that hold every variable, so that reading one whole or by a computed name reads all.
const ALL_VARIABLES: &[&str] = &["import.meta.env", "process.env"];

/// At least one file reads `name`, every one that does runs on a server only, and no other file
/// reads the variables as a whole.
pub(super) fn only_on_the_server(files: &[(String, String)], name: &str) -> bool {
    let mut read = false;
    for (path, content) in files {
        let is_source = SOURCES.iter().any(|end| path.ends_with(end));
        if !is_source || path.split('/').any(|folder| folder == "node_modules") {
            continue;
        }
        let server = is_server_file(path, content, name) && !is_loaded(files, path);
        if !server && (content.contains(name) || reads_all(content)) {
            return false;
        }
        read |= server && content.lines().any(|line| in_code(line, name));
    }
    read
}

/// Whether a page or another file names a script: `src="/scripts/app.js"`, `from '../scripts/key'`.
fn is_loaded(files: &[(String, String)], path: &str) -> bool {
    let Some((_, script)) = path.rsplit_once("scripts/") else {
        return false;
    };
    let script = script.rsplit_once('.').map_or(script, |(stem, _)| stem);
    let named = format!("scripts/{script}");
    files
        .iter()
        .any(|(other, content)| other != path && content.contains(&named))
}

fn in_code(line: &str, name: &str) -> bool {
    let start = line.trim_start();
    !["//", "/*", "*"].iter().any(|mark| start.starts_with(mark)) && line.contains(name)
}

fn reads_all(content: &str) -> bool {
    ALL_VARIABLES.iter().any(|object| {
        content.match_indices(object).any(|(at, _)| {
            let after = content[at + object.len()..].trim_start();
            let after = after.strip_prefix('?').unwrap_or(after);
            !after.starts_with('.')
        })
    })
}

/// A file that a framework or a runtime never puts into a bundle for the browser. The folders of
/// Next.js say so only for a variable with its prefix.
fn is_server_file(path: &str, content: &str, name: &str) -> bool {
    let mut folders: Vec<&str> = path.split('/').collect();
    let file = folders.pop().unwrap_or_default();
    let stem = file.split('.').next().unwrap_or_default();
    // The app itself, or one of several in the repository.
    let own = match folders.as_slice() {
        ["apps" | "packages", _, rest @ ..] => rest,
        all => all,
    };
    let in_src = own.strip_prefix(&["src"]).unwrap_or(own);
    let next = name.starts_with("NEXT_PUBLIC_");
    let route = in_src.first() == Some(&"app") && stem == "route" && !file.ends_with('x');
    let marked = content.lines().any(|line| {
        let line = line.trim_end().trim_end_matches(';');
        matches!(line, "import 'server-only'" | "import \"server-only\"")
    });
    (next && (route || in_src.starts_with(&["pages", "api"])))
        || own.first() == Some(&"scripts")
        || own.starts_with(&["supabase", "functions"])
        || marked
}
