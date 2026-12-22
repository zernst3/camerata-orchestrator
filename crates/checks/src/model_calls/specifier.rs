//! The SDK module an import specifier names, in every form a Deno edge function writes one
//! (#723): `npm:` and `jsr:` specifiers, CDN URLs (esm.sh with its pinned builds, jsDelivr,
//! unpkg, Skypack, JSPM) and `deno.land/x`, each with its version, query and entry file dropped.
//! A bare npm specifier comes back as it is, with its version dropped.
//!
//! The forms are the ones stack detection reads (`camerata_ai_detect`, the `NPM_CDNS` table and
//! its `deno.land/x` rule), so an import that arms the `ai-app` domain binds its SDK here too.

/// The files a CDN or `deno.land/x` URL ends with that are the package's entry, not a sub-path
/// of it: `deno.land/x/openai/mod.ts`, jsDelivr's `+esm`, JSPM's `index.mjs`.
const ENTRY_FILES: &[&str] = &[
    "+esm",
    "mod.ts",
    "mod.js",
    "index.js",
    "index.mjs",
    "index.ts",
];

/// The SDK module of an import specifier: `npm:openai@4`, `jsr:@openai/openai@^4`,
/// `https://esm.sh/v135/openai@4.20.0?target=deno` and `https://deno.land/x/openai@v4/mod.ts`
/// are all `openai`.
pub(super) fn module_of(specifier: &str) -> String {
    let mut s = specifier.trim();
    let mut jsr = false;
    if let Some(rest) = s.strip_prefix("npm:") {
        s = rest;
    } else if let Some(rest) = s.strip_prefix("jsr:") {
        s = rest;
        jsr = true;
    }
    if let Some(rest) = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
    {
        // A query or a fragment selects a build of the same module (`?target=deno`).
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        s = url_path(host, path);
        if s.is_empty() {
            return String::new();
        }
    }
    let s = s.trim_start_matches('/');
    let mut parts = s.split('/');
    let mut package = Vec::new();
    if let Some(first) = parts.next() {
        if first.starts_with('@') {
            let name = match parts.next() {
                Some(second) => format!("{first}/{}", strip_version(second)),
                None => first.to_string(),
            };
            match jsr
                .then(|| camerata_ai_detect::jsr_npm_name(&name))
                .flatten()
            {
                Some(npm) => package.push(npm.to_string()),
                None => package.push(name),
            }
        } else {
            package.push(strip_version(first).to_string());
        }
    }
    package.extend(parts.map(str::to_string));
    package.join("/")
}

/// The npm-style path a CDN or `deno.land/x` URL serves (`openai@4.20.0`, `@scope/name/sub`),
/// with the host's own prefix and build segment and the entry file dropped. Empty for a
/// `deno.land/x/ai` URL: that is another project than the Vercel AI SDK, so it names no SDK.
fn url_path<'s>(host: &str, path: &'s str) -> &'s str {
    let mut path = path.trim_start_matches('/');
    path = path.strip_prefix("npm/").unwrap_or(path);
    path = path.strip_prefix("npm:").unwrap_or(path);
    if host == "deno.land" {
        let Some(rest) = path.strip_prefix("x/") else {
            return path;
        };
        if strip_version(rest.split('/').next().unwrap_or_default()) == "ai" {
            return "";
        }
        path = rest;
    }
    // esm.sh: `*` marks a build with no external dependencies; a leading `v135/` or `stable/`
    // pins the build.
    path = path.trim_start_matches('*');
    if let Some((first, after)) = path.split_once('/') {
        let pinned = first == "stable"
            || (first.len() > 1
                && first.starts_with('v')
                && first[1..].bytes().all(|b| b.is_ascii_digit()));
        if pinned {
            path = after.trim_start_matches('*');
        }
    }
    for entry in ENTRY_FILES {
        if let Some(stem) = path.strip_suffix(entry).and_then(|p| p.strip_suffix('/')) {
            return stem;
        }
    }
    path
}

fn strip_version(segment: &str) -> &str {
    segment.split('@').next().unwrap_or(segment)
}
