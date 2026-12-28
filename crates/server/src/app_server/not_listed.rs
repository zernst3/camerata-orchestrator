//! The code files of a repository that no agent listed (#1776). An address in one of them would look
//! as if the server did not have it, so they are a gap in its list.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::onboard::files::{
    has_code_ext, is_not_inspected_type, is_regular_file_inside, is_smart_contract_type,
    ExtractedRepo, MAX_FILE_BYTES, MAX_SECRET_SCAN_BYTES,
};

/// The languages the inspection does not read yet in which a server may be written.
const NOT_READ_SERVERS: &[&str] = &[
    ".aspx", ".cshtml", ".razor", ".vb", ".fs", ".fsx", ".ex", ".exs", ".erl", ".clj", ".hs",
    ".groovy", ".jsp", ".phtml", ".lua", ".pl", ".pm",
];

/// Files that are read, sent to an agent and can hold no address.
const NO_CODE: &[&str] = &[
    ".md", ".mdx", ".txt", ".css", ".scss", ".less", ".sql", ".lock", ".csv", ".svg",
];

/// Data and settings. They hold an address only when they describe one.
const DATA: &[&str] = &[".json", ".jsonc", ".json5", ".yaml", ".yml", ".toml"];

/// What the name of a file that describes addresses holds: an API description, or the settings of
/// a host that sends addresses on.
const DESCRIBES: &[&str] = &[
    "openapi",
    "swagger",
    "api",
    "rout",
    "spec",
    "serverless",
    "vercel",
    "firebase",
    "gateway",
    "wrangler",
    "netlify",
    "template",
];

/// Folders the inspection leaves out that hold what others wrote, or what a tool made and nobody
/// runs as the server.
const NOT_OF_THIS_APP: &[&str] = &[
    "node_modules",
    "bower_components",
    "jspm_packages",
    "Pods",
    "DerivedData",
    "venv",
    "coverage",
    "storybook-static",
    "__pycache__",
    "__snapshots__",
    "node_modules.bin",
];

/// The names of files a tool writes that hold no address of a server.
const WRITTEN_BY_TOOLS: &[&str] = &[
    ".min.js",
    ".min.css",
    ".bundle.js",
    ".map",
    ".d.ts",
    ".d.mts",
    "routetree.gen.ts",
    ".pb.ts",
    ".pb.go",
    ".pb.cc",
    ".pb.h",
    "_pb2.py",
    "_pb2.pyi",
    ".dart",
];

/// Why files left out for their name were not listed.
pub(crate) const BY_NAME: &str =
    "the inspection leaves out files in such a folder or with such a name";

/// The same, for a client that a tool wrote: it holds calls and no address of a server.
pub(crate) const A_CLIENT: &str = "a client that a tool wrote, so its calls are not compared";

/// How many files left out for their name may hold an address, and how many are only a client.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct LeftOut {
    servers: usize,
    clients: usize,
}

/// Look into the files of `root` that the inspection leaves out for their name (`src/build/`,
/// `api.gen.go`). They are read here only to see whether an address may stand in them.
fn left_out_by_name(root: &Path, paths: &[String]) -> LeftOut {
    let mut out = LeftOut::default();
    for path in paths.iter().filter(|p| may_answer(p) && !of_others(p)) {
        if !is_regular_file_inside(root, &root.join(path)) {
            continue;
        }
        match kind_on_disk(root, path, MAX_FILE_BYTES) {
            Kind::Server => out.servers += 1,
            Kind::Client => out.clients += 1,
            Kind::Neither => {}
        }
    }
    out
}

/// What a file that is left out holds. One that cannot be opened, or is larger than `most`, counts
/// as a server: nobody can say.
fn kind_on_disk(root: &Path, path: &str, most: usize) -> Kind {
    let full = root.join(path);
    let small = std::fs::metadata(&full).is_ok_and(|m| m.len() <= most as u64);
    let text = small.then(|| std::fs::read(&full).ok()).flatten();
    text.map_or(Kind::Server, |bytes| {
        kind_of(&String::from_utf8_lossy(&bytes))
    })
}

/// Whether a server may stand in a file that the inspection of `root` leaves out. A file excluded by
/// agreement is not opened, so its name decides, and so it does for one that nobody can open.
pub(crate) fn may_hold_a_server(root: &Path, found: &ExtractedRepo) -> bool {
    let by_name = [
        &found.excluded_by_agreement,
        &found.skipped_unreadable,
        &found.not_inspected,
        &found.names_not_text,
        &found.symlinks,
    ];
    let to_open = [
        &found.generated,
        &found.skipped_oversize,
        &found.skipped_beyond_cap,
        &found.skipped_long_line,
        &found.skipped_too_deep,
        &found.too_deep_on_disk,
    ];
    let counts = |path: &&String| may_answer(path) && !of_others(path);
    !(found.submodules.is_empty() && found.excluded_submodules.is_empty())
        || found.unrecognized.iter().any(|path| holds_routes(path))
        || by_name.into_iter().flatten().any(|path| counts(&path))
        || to_open.into_iter().flatten().filter(counts).any(|path| {
            matches!(
                kind_on_disk(root, path, MAX_SECRET_SCAN_BYTES),
                Kind::Server
            )
        })
        || left_out_by_name(root, &found.excluded_noise_paths).servers > 0
}

/// Whether a file of a type nobody knows is known to hold addresses: `conf/routes`.
fn holds_routes(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name == "routes" || name.ends_with(".routes")
}

/// Whether a path stands among what others wrote or a tool made. `vendor` is the usual folder of
/// copied packages, but below the app's own folders it is a word of the app.
fn of_others(path: &str) -> bool {
    const OWN: &[&str] = &[
        "src", "app", "apps", "lib", "server", "api", "routes", "pages",
    ];
    let lower = path.to_ascii_lowercase();
    let folders: Vec<&str> = path.split('/').collect();
    let folders = &folders[..folders.len() - 1];
    let mut own = false;
    let left_out = folders.iter().any(|folder| {
        own |= OWN.contains(folder);
        folder.starts_with('.') || NOT_OF_THIS_APP.contains(folder) || (*folder == "vendor" && !own)
    });
    left_out || WRITTEN_BY_TOOLS.iter().any(|end| lower.ends_with(end))
}

enum Kind {
    Server,
    Client,
    Neither,
}

fn kind_of(text: &str) -> Kind {
    // A text that begins like an address.
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"["'`]/[A-Za-z0-9_:{\[<$*]"#).expect("a pattern of this file")
    });
    static SERVER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?x)[Rr]out(?:e|er|es|ing)\b | Router | Controller | Handle(?:r|Func)\b
              | \bHttp(?:Get|Post|Put|Patch|Delete)\b | \b(?:express|fastify|koa|hono)\b
              | \b(?:app|server|mux)\.(?:get|post|put|patch|delete|all|use)\b | \breq\b",
        )
        .expect("a pattern of this file")
    });
    static CLIENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)axios|\bfetch\s*\(|XMLHttpRequest|HttpClient|useQuery|useMutation|createApi\b|\brequest\s*[<(]",
        )
        .expect("a pattern of this file")
    });
    match (SERVER.is_match(text), ADDRESS.is_match(text)) {
        (true, _) => Kind::Server,
        (false, true) if CLIENT.is_match(text) => Kind::Client,
        (false, true) => Kind::Server,
        (false, false) => Kind::Neither,
    }
}

/// How many files were not listed, by why.
#[derive(Debug, Clone, Default)]
pub(crate) struct NotListed(Vec<(usize, &'static str)>);

impl NotListed {
    /// The files of a walk of `root` that no agent will list.
    pub(crate) fn of_walk(root: &Path, found: &ExtractedRepo) -> Self {
        let mut out = Self::default();
        for (why, paths) in [
            ("too large to read", &found.skipped_oversize),
            (
                "over the limit on the number of files",
                &found.skipped_beyond_cap,
            ),
            ("they could not be read as text", &found.skipped_unreadable),
            ("a line in them is too long", &found.skipped_long_line),
            ("too deeply nested to read", &found.skipped_too_deep),
            ("too deeply nested to read", &found.too_deep_on_disk),
            ("excluded by agreement", &found.excluded_by_agreement),
            ("they say that they are generated", &found.generated),
            (
                "a type the inspection does not read yet",
                &found.not_inspected,
            ),
            ("their name cannot be read", &found.names_not_text),
            ("links are not followed", &found.symlinks),
        ] {
            out.add(why, paths);
        }
        out.add_left_out(left_out_by_name(root, &found.excluded_noise_paths));
        out.add_unknown(&found.unrecognized);
        out.count("a submodule that was not fetched", found.submodules.len());
        out
    }

    /// Count the files among `paths` that may hold an address.
    fn add<'p>(&mut self, why: &'static str, paths: impl IntoIterator<Item = &'p String>) {
        self.count(why, paths.into_iter().filter(|p| may_answer(p)).count());
    }

    pub(crate) fn count(&mut self, why: &'static str, files: usize) {
        match self.0.iter_mut().find(|(_, w)| *w == why) {
            Some((n, _)) => *n += files,
            None => self.0.push((files, why)),
        }
    }

    /// Count what [`left_out_by_name`] found.
    fn add_left_out(&mut self, left: LeftOut) {
        self.count(BY_NAME, left.servers);
        self.count(A_CLIENT, left.clients);
    }

    /// Count the files of a type nobody knows that are known to hold addresses: `conf/routes`.
    fn add_unknown(&mut self, paths: &[String]) {
        let files = paths.iter().filter(|path| holds_routes(path)).count();
        self.count("a type the inspection does not read", files);
    }

    /// The reasons with at least one file.
    pub(crate) fn reasons(&self) -> impl Iterator<Item = (usize, &'static str)> + '_ {
        self.0.iter().copied().filter(|(files, _)| *files > 0)
    }
}

fn has_ending(path: &str, types: &[&str]) -> bool {
    let lower = path.to_ascii_lowercase();
    types.iter().any(|t| lower.ends_with(t))
}

/// Whether a file of a type the inspection does not read may hold a server.
fn may_be_a_server_not_read(path: &str) -> bool {
    is_not_inspected_type(path)
        && !is_smart_contract_type(path)
        && has_ending(path, NOT_READ_SERVERS)
}

/// Whether a file that is read can hold neither a call nor an address.
pub(super) fn holds_no_code(path: &str) -> bool {
    has_ending(path, NO_CODE)
}

fn may_answer(path: &str) -> bool {
    if is_not_inspected_type(path) {
        return may_be_a_server_not_read(path);
    }
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let describes = || DESCRIBES.iter().any(|word| name.contains(word));
    has_code_ext(path) && !holds_no_code(path) && (!has_ending(path, DATA) || describes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_that_may_hold_an_address_count() {
        let paths = |list: &[&str]| list.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let mut left = NotListed::default();
        left.add(
            "too large",
            &paths(&["src/server.js", "docs/a.md", "a.css", "logo.png"]),
        );
        left.add("too large", &paths(&["src/routes.py"]));
        left.add(
            "not read",
            &paths(&["lib/router.ex", "Token.sol", "a.graphql"]),
        );
        left.add("generated", &paths(&["package-lock.json.md"]));
        // Data holds an address only when it describes one.
        left.add(
            "data",
            &paths(&["src/countries.json", "compose.yaml", "docs/openapi.yaml"]),
        );
        left.add_unknown(&paths(&["conf/routes", "Makefile"]));
        assert_eq!(
            left.reasons().collect::<Vec<_>>(),
            [
                (2, "too large"),
                (1, "not read"),
                (1, "data"),
                (1, "a type the inspection does not read")
            ]
        );
    }

    #[test]
    fn a_file_left_out_for_its_name_counts_when_an_address_may_stand_in_it() {
        let root = tempfile::tempdir().unwrap();
        let route = "router.get('/orders', list);\n";
        let files = [
            ("internal/api/api.gen.go", "r.Get(\"/orders\", list)\n"),
            ("src/generated/routes.ts", route),
            ("src/build/routes.js", route),
            ("src/vendor/routes.js", route),
            // What others wrote, what a tool made, and what holds no address.
            ("node_modules/express/index.js", route),
            ("vendor/github.com/x/mux.go", route),
            (".next/server/app.js", route),
            ("web/src/routeTree.gen.ts", route),
            (
                "src/generated/types.ts",
                "export type Order = { id: string };\n",
            ),
            // Calls only.
            (
                "web/src/generated/api.ts",
                "export const list = () => axios.get('/orders');\n",
            ),
        ];
        for (path, text) in files {
            let full = root.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, text).unwrap();
        }
        let all: Vec<String> = files.iter().map(|(path, _)| path.to_string()).collect();
        let left = left_out_by_name(root.path(), &all);
        assert_eq!((left.servers, left.clients), (4, 1));
    }
}
