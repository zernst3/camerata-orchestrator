//! The short names for folders that a framework sets by itself: `$lib` of SvelteKit, `~` of Nuxt.
//!
//! The file that says them is written by a build and is in no repository. It is added here as the
//! framework writes it, for the reader of imports alone.

use std::collections::BTreeSet;

type Files = [(String, String)];

/// The settings that the framework or another file of the folder stands for.
pub(super) fn added(files: &Files) -> Vec<(String, String)> {
    let paths: BTreeSet<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
    let mut added = Vec::new();
    for (path, text) in files {
        let (folder, name) = path.rsplit_once('/').map_or(("", path.as_str()), |p| p);
        let here = |name: &str| match folder {
            "" => name.to_string(),
            _ => format!("{folder}/{name}"),
        };
        let has = |name: &str| paths.contains(here(name).as_str());
        let settings = here("tsconfig.json");
        let is_config = |of: &str| {
            name.strip_prefix(of)
                .is_some_and(|n| n.starts_with(".config."))
        };
        if name == "jsconfig.json" {
            if !has("tsconfig.json") {
                added.push((settings, text.clone()));
            }
            continue;
        }
        let (written, names) = if is_config("svelte") {
            (".svelte-kit/tsconfig.json", kit())
        } else if is_config("nuxt") {
            let app = here("app/");
            let is_new = paths.range(app.as_str()..).next();
            let is_new = is_new.is_some_and(|path| path.starts_with(&app));
            (".nuxt/tsconfig.json", nuxt(is_new))
        } else if is_config("vite") && says_its_folder(text) {
            if !has("tsconfig.json") && !has("jsconfig.json") {
                added.push((settings, paths_to(&[("@/*", "src/*")])));
            }
            continue;
        } else {
            continue;
        };
        if has(written) {
            continue;
        }
        added.push((here(written), names));
        let own = files.iter().find(|(path, _)| *path == settings);
        // Nuxt 4 names its settings as `references`.
        let is_split = |(_, text): &(String, String)| {
            text.contains("\"references\"") && !text.contains("\"extends\"")
        };
        let is_open = own.map_or(!has("jsconfig.json"), is_split);
        if is_open {
            added.retain(|(path, _)| *path != settings);
            added.push((settings, format!("{{\"extends\":\"./{written}\"}}")));
        }
    }
    added
}

fn kit() -> String {
    paths_to(&[("$lib", "../src/lib"), ("$lib/*", "../src/lib/*")])
}

fn nuxt(has_an_app_folder: bool) -> String {
    let app = if has_an_app_folder {
        "../app/*"
    } else {
        "../*"
    };
    paths_to(&[
        ("~/*", app),
        ("@/*", app),
        ("~~/*", "../*"),
        ("@@/*", "../*"),
    ])
}

fn paths_to(names: &[(&str, &str)]) -> String {
    let names = names
        .iter()
        .map(|(name, to)| format!("\"{name}\":[\"{to}\"]"));
    let names: Vec<String> = names.collect();
    format!(
        "{{\"compilerOptions\":{{\"paths\":{{{}}}}}}}",
        names.join(",")
    )
}

/// `alias: { '@': path.resolve(__dirname, './src') }`
fn says_its_folder(text: &str) -> bool {
    let after = text.split_once("alias").map_or("", |(_, after)| after);
    let of = ["'@':", "\"@\":", "'@/':", "'@',", "\"@\","];
    let own = of.iter().find_map(|key| after.split_once(key));
    let value = own.and_then(|(_, value)| value.lines().next());
    value.is_some_and(|value| {
        ["src'", "src\"", "src/'", "src/\""]
            .iter()
            .any(|s| value.contains(s))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn added_to(files: &[(&str, &str)]) -> Vec<String> {
        let files = files.iter().map(|(p, t)| (p.to_string(), t.to_string()));
        let files: Vec<(String, String)> = files.collect();
        added(&files).into_iter().map(|(path, _)| path).collect()
    }

    #[test]
    fn only_what_is_missing_is_added() {
        let kit = [
            ("web/svelte.config.js", ""),
            ("web/tsconfig.json", "{\"extends\": \"x\"}"),
        ];
        assert_eq!(added_to(&kit), ["web/.svelte-kit/tsconfig.json"]);
        assert_eq!(
            added_to(&kit[..1]),
            ["web/.svelte-kit/tsconfig.json", "web/tsconfig.json"]
        );
        let written = [kit[0], kit[1], ("web/.svelte-kit/tsconfig.json", "{}")];
        assert!(added_to(&written).is_empty());
        assert_eq!(added_to(&[("jsconfig.json", "{}")]), ["tsconfig.json"]);
        assert!(added_to(&[("jsconfig.json", "{}"), ("tsconfig.json", "{}")]).is_empty());
        assert!(added_to(&[("vite.config.ts", "plugins: []"), ("a.ts", "")]).is_empty());
        let vite = "resolve: { alias: { '@': path.resolve(__dirname, './src') } }";
        assert_eq!(added_to(&[("vite.config.js", vite)]), ["tsconfig.json"]);
        assert!(added_to(&[("vite.config.js", vite), ("tsconfig.json", "{}")]).is_empty());
    }
}
