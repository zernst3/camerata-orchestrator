//! The packages of a repository: a folder with a `package.json`. A server belongs to one of
//! them, so two servers of one repository are never taken for one.

use std::borrow::Cow;
use std::collections::BTreeSet;

use crate::extract::resolver::directory_of;

/// One package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Package {
    /// The folder, empty for the top of the repository.
    pub(crate) folder: String,
    pub(crate) name: String,
    /// Every package it names as a dependency.
    pub(crate) uses: BTreeSet<String>,
    pub(crate) scripts: Vec<String>,
    /// `"proxy"`: where the development server of Create React App sends what it does not know.
    pub(crate) proxy: Option<String>,
}

/// The packages, the deepest folder first.
#[derive(Debug, Default)]
pub(crate) struct Packages(Vec<Package>);

impl Packages {
    pub(crate) fn read(files: &[(String, String)]) -> Self {
        let mut all: Vec<Package> = files
            .iter()
            .filter(|(p, _)| p == "package.json" || p.ends_with("/package.json"))
            .filter_map(|(path, text)| {
                let json: serde_json::Value = serde_json::from_str(text).ok()?;
                let uses = ["dependencies", "devDependencies", "peerDependencies"]
                    .iter()
                    .filter_map(|k| json.get(k)?.as_object())
                    .flat_map(|o| o.keys().cloned())
                    .collect();
                let scripts = json
                    .get("scripts")
                    .and_then(|s| s.as_object())
                    .into_iter()
                    .flatten()
                    .filter_map(|(_, v)| v.as_str().map(str::to_string))
                    .collect();
                let text = |key| Some(json.get(key)?.as_str()?.to_string());
                Some(Package {
                    folder: directory_of(path).to_string(),
                    name: text("name").unwrap_or_default(),
                    uses,
                    scripts,
                    proxy: text("proxy"),
                })
            })
            .collect();
        all.sort_by(|a, b| (b.folder.len(), &a.folder).cmp(&(a.folder.len(), &b.folder)));
        Packages(all)
    }

    pub(crate) fn all(&self) -> &[Package] {
        &self.0
    }

    /// The nearest package around `path`.
    pub(crate) fn of(&self, path: &str) -> Option<&Package> {
        self.0.iter().find(|p| within(path, &p.folder))
    }

    /// The folder of the nearest package, empty without one.
    pub(crate) fn folder_of(&self, path: &str) -> &str {
        self.of(path).map_or("", |p| p.folder.as_str())
    }
}

/// The package an import names, without the signs of Deno: `npm:hono@4/cors`,
/// `jsr:@hono/hono`, `https://deno.land/x/hono@v4.3.11/mod.ts` and `https://esm.sh/hono@4` are
/// all Hono.
pub(crate) fn package_name(specifier: &str) -> Cow<'_, str> {
    let from_deno = ["npm:", "jsr:"]
        .iter()
        .find_map(|start| specifier.strip_prefix(start))
        .map(|rest| rest.trim_start_matches('/'));
    let from_web = [
        "https://deno.land/x/",
        "https://esm.sh/",
        "https://cdn.skypack.dev/",
    ]
    .iter()
    .find_map(|start| specifier.strip_prefix(start));
    let Some(rest) = from_deno.or(from_web) else {
        return Cow::Borrowed(specifier);
    };
    let rest = rest.split('?').next().unwrap_or(rest);
    let mut segments: Vec<&str> = rest.split('/').collect();
    // The version stands behind the name, and the name may start with an `@` of its own.
    let name = usize::from(rest.starts_with('@'));
    if let Some(last) = segments.get_mut(name) {
        *last = last.split('@').next().unwrap_or(last);
    }
    if matches!(segments.last(), Some(&("mod.ts" | "index.ts"))) {
        segments.pop();
    }
    let plain = segments.join("/");
    let plain = plain
        .strip_prefix("@hono/hono")
        .map_or(plain.clone(), |rest| format!("hono{rest}"));
    Cow::Owned(
        plain
            .strip_suffix(".ts")
            .map_or(plain.clone(), str::to_string),
    )
}

/// Whether `path` lies in `folder`; everything lies in the empty one.
pub(crate) fn within(path: &str, folder: &str) -> bool {
    below(path, folder).is_some()
}

/// `path` as seen from `folder`.
pub(crate) fn below<'p>(path: &'p str, folder: &str) -> Option<&'p str> {
    if folder.is_empty() {
        return Some(path);
    }
    path.strip_prefix(folder)?.strip_prefix('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_package_is_the_same_in_every_way_deno_writes_it() {
        for (written, name) in [
            ("hono", "hono"),
            ("npm:hono", "hono"),
            ("npm:hono@4.3.11", "hono"),
            ("npm:hono@4/cors", "hono/cors"),
            ("npm:/express@4.18.2", "express"),
            ("jsr:@hono/hono@^4", "hono"),
            ("jsr:@hono/hono/cors", "hono/cors"),
            ("npm:@hono/zod-openapi@1", "@hono/zod-openapi"),
            ("https://deno.land/x/hono@v4.3.11/mod.ts", "hono"),
            ("https://deno.land/x/hono/middleware.ts", "hono/middleware"),
            ("https://esm.sh/hono@4?target=deno", "hono"),
            ("./hono.ts", "./hono.ts"),
            ("https://example.com/hono", "https://example.com/hono"),
        ] {
            assert_eq!(package_name(written), name, "{written}");
        }
    }

    #[test]
    fn the_nearest_package_wins_and_a_name_that_only_starts_the_same_is_another_folder() {
        let file = |p: &str, t: &str| (p.to_string(), t.to_string());
        let packages = Packages::read(&[
            file("package.json", r#"{"name":"all"}"#),
            file(
                "apps/web/package.json",
                r#"{"name":"web","dependencies":{"next":"16"}}"#,
            ),
            file("apps/broken/package.json", "{"),
        ]);
        assert_eq!(packages.folder_of("apps/web/src/a.ts"), "apps/web");
        assert_eq!(packages.folder_of("apps/website/a.ts"), "");
        assert_eq!(packages.folder_of("apps/broken/a.ts"), "");
        assert!(packages
            .of("apps/web/a.ts")
            .is_some_and(|p| p.uses.contains("next")));
        assert!(Packages::read(&[]).of("a.ts").is_none());
    }
}
