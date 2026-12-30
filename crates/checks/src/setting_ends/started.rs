//! The names that one program of the app is given: by a service of a compose file, a `Dockerfile`,
//! or the manifest of a host. [`super::programs`] says whether a setting is there for every program.
//! This only asks whether anybody reads the name, and for that one place is enough.

use std::collections::{BTreeMap, BTreeSet};

use super::deployment::{compose, docker, fly, Named, Service};
use super::example_file::at;
use super::form::{Ends, Kind, Near, Set, SettingName};
use super::images::{build, lies_in, mounted, Images};
use super::names::{is_other_order, near};
use super::parts::plain;
use super::programs::{
    is_compose, is_dockerfile, is_host, is_of_somebody, is_published, joined, plain_image,
};
use crate::arch_checker::RepoView;
use crate::client_server::server::packages::Packages;
use crate::client_server::Place;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// What the base of an image, the shell or the language reads by itself.
const OF_THE_SYSTEM: [&str; 27] = [
    "CI",
    "DEBIAN_",
    "DISPLAY",
    "DOCKER_",
    "GIT_",
    "GUNICORN_",
    "HF_",
    "HOME",
    "HOST",
    "JAVA_",
    "LANG",
    "LC_",
    "LD_",
    "NODE_",
    "NPM_",
    "PATH",
    "PIP_",
    "PLAYWRIGHT_",
    "PNPM_",
    "POETRY_",
    "PORT",
    "PYTHON",
    "SHELL",
    "TERM",
    "TZ",
    "USER",
    "UV_",
];

/// Keys that hold names of settings in a file of a host.
const HOLDERS: [&str; 6] = [
    "env",
    "envVars",
    "env_variables",
    "environment",
    "environment_variables",
    "vars",
];

/// Names of folders and packages that show no project.
const EVERYBODYS: [&str; 10] = [
    "backend", "client", "common", "core", "frontend", "server", "test", "tests", "utils", "worker",
];

/// What one program gets.
struct Block<'f> {
    path: &'f str,
    /// The folder that shows the package.
    folder: String,
    names: Vec<Named<'f>>,
    runs: Runs,
    /// The files and folders whose code the program has.
    has: Vec<String>,
    /// It is built from the repository, or shares its settings with something that is.
    is_built: bool,
}

/// What the files show about the program that gets some names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Runs {
    /// Code of the repository.
    TheApp,
    /// Nothing is known.
    Something,
    /// A program of somebody else, or a step that builds one.
    Others,
}

pub(super) fn read(repo: &RepoView<'_>, packages: &Packages, ends: &mut Ends) {
    let files = repo.files;
    let projects = projects(repo, packages);
    ends.projects.clone_from(&projects);
    let own = || files.iter().filter(|(path, _)| !skipped(path));
    let mut blocks: Vec<Block<'_>> = Vec::new();
    let composed: Vec<(&str, Vec<Service<'_>>)> = own()
        .filter(|(path, _)| is_compose(path))
        .map(|(path, text)| (path.as_str(), compose(text).0))
        .collect();
    let services = || composed.iter().flat_map(|(_, all)| all);
    let built: BTreeSet<&str> = services()
        .filter(|s| s.context.is_some())
        .filter_map(|s| s.image.map(plain_image))
        .collect();
    let images = Images::read(repo.files, &composed);
    // A program that has none of the code that reads settings is another one.
    let reading: BTreeSet<&str> = ends.reads.iter().map(|r| r.place.file.as_str()).collect();
    let reads_there = |has: &Vec<String>| {
        let is_in = |file: &&str| has.iter().any(|part| lies_in(file, part));
        reading.is_empty() || reading.iter().any(is_in)
    };
    // The code that a service surely has.
    let has = |folder: &str, service: &Service<'_>| -> Option<Vec<String>> {
        let has = match (service.context, service.image) {
            (Some(_), _) => images.of_service(folder, service),
            (None, Some(image))
                if is_of(&projects, image) || built.contains(plain_image(image)) =>
            {
                Some(vec![String::new()])
            }
            _ => mounted(folder, service),
        };
        has.filter(&reads_there)
    };
    // `compose.gpu.yml` changes a service that stands in the file beside it.
    let of_app: BTreeMap<(&str, &str), Vec<String>> = composed
        .iter()
        .flat_map(|(path, all)| all.iter().map(|s| (directory_of(path), s)))
        .filter_map(|(folder, s)| Some(((folder, s.name), has(folder, s)?)))
        .collect();
    // A `Dockerfile` that begins with a database, and has no code that reads settings.
    let is_store = |file: &str| {
        let beside = images.beside_a_program(file);
        beside.is_some_and(|parts| !reads_there(&parts))
    };
    let of_app_named = |folder, name| of_app.contains_key(&(folder, name));
    for (path, services) in &composed {
        let of_path = |s: &Service<'_>| {
            let folder = directory_of(path);
            let beside = || of_app.get(&(folder, s.name)).filter(|_| s.image.is_none());
            has(folder, s).or_else(|| beside().cloned())
        };
        // A part that several services share is for the app when all of them are.
        let users: Vec<&Service<'_>> = services.iter().filter(|s| s.takes_shared).collect();
        let is_app_alone = users.iter().all(|s| of_path(s).is_some());
        let of_users: Vec<String> = match users.is_empty() {
            true => services.iter().filter_map(of_path).flatten().collect(),
            false => users.iter().filter_map(|s| of_path(s)).flatten().collect(),
        };
        for service in services {
            let of_app = match service.is_shared {
                true => Some(of_users.clone()).filter(|all| !all.is_empty()),
                false => of_path(service),
            };
            let of_app = of_app.filter(|_| is_app_alone || !(service.is_shared || service.lends));
            let image = service.image.map(plain_image);
            let is_of_others = service.context.is_none() && image.is_some_and(is_published);
            let folder = directory_of(path);
            // What another service or file changes may be for the app.
            let is_alone = !service.lends
                && !image.is_some_and(|image| built.contains(image))
                && !of_app_named(folder, service.name);
            let is_of_somebody = match (service.context, service.image) {
                (None, Some(image)) => is_of_somebody(image),
                _ => build(folder, service).is_some_and(|(_, file)| is_store(&file)),
            };
            if is_of_somebody && is_alone {
                let lines = service.given.iter();
                let lines = lines.map(|(_, line)| at(path, line + 1));
                let lines = lines.map(|place| (place.file, place.line));
                ends.of_others.extend(lines);
            }
            // What only builds the image.
            blocks.push(Block {
                path,
                folder: folder.to_string(),
                names: service.args.clone(),
                runs: Runs::Others,
                has: Vec::new(),
                is_built: false,
            });
            blocks.push(Block {
                path,
                folder: service
                    .context
                    .and_then(|context| joined(folder, context))
                    .unwrap_or_else(|| folder.to_string()),
                names: service.given.clone(),
                runs: if is_of_others {
                    Runs::Others
                } else if of_app.is_some() {
                    Runs::TheApp
                } else {
                    Runs::Something
                },
                has: of_app.unwrap_or_default(),
                is_built: service.context.is_some()
                    || service.is_shared
                    || mounted(folder, service).is_some(),
            });
        }
    }
    for (path, text) in own() {
        let file = path.rsplit('/').next().unwrap_or(path);
        let folder = directory_of(path);
        let mut parts = vec![folder.to_string()];
        let (names, is_own) = if is_dockerfile(path) {
            let docker = docker(text);
            if is_store(path) {
                ends.stores
                    .extend(Some(folder).filter(|f| !f.is_empty()).map(str::to_string));
                let lines = docker.named.iter().map(|(_, line)| at(path, line + 1));
                let lines = lines.map(|place| (place.file, place.line));
                ends.of_others.extend(lines);
            }
            blocks.push(Block {
                path,
                folder: directory_of(path).to_string(),
                names: docker.of_others,
                runs: Runs::Others,
                has: Vec::new(),
                is_built: false,
            });
            let has = images.of_file(path).filter(&reads_there);
            let is_own = has.is_some();
            parts = has.unwrap_or_default();
            (docker.named, is_own)
        } else if file == "fly.toml" {
            (fly(text).names, true)
        } else if matches!(file, "app.json" | "vercel.json") {
            (of_json(text), true)
        } else if file.ends_with(".toml") && is_host(path, text) {
            (of_toml(text), true)
        } else if is_host(path, text) && (file.ends_with(".yml") || file.ends_with(".yaml")) {
            // A file for Kubernetes may start a program of somebody else.
            let is_of_kubernetes = text.lines().any(|line| line.starts_with("kind:"));
            (of_yaml(text), !is_of_kubernetes)
        } else {
            continue;
        };
        blocks.push(Block {
            path,
            folder: directory_of(path).to_string(),
            names,
            runs: match is_own {
                true => Runs::TheApp,
                false => Runs::Something,
            },
            has: parts,
            is_built: true,
        });
    }
    let read: BTreeSet<&str> = ends.reads.iter().map(|r| r.name.as_str()).collect();
    let mut found = Vec::new();
    ends.started = blocks.iter().map(names_of).collect();
    for block in blocks {
        let is_for_others = |name: &str| {
            // `NODE_NV` beside `NODE_ENV` in the code is a name of the app, or was meant to be.
            let first = |name: &str| name.split('_').next().map(str::to_string);
            let is_like = |r: &&&str| match near(r, name) {
                Some(Near::Slip) => true,
                Some(near) => near <= Near::Similar && first(r) == first(name),
                None => false,
            };
            is_of_the_system(name) && !read.iter().any(|r| is_like(&r))
        };
        let given: BTreeSet<&str> = block.names.iter().map(|(name, _)| *name).collect();
        // A program that gets two settings of the app is the app.
        let is_own = match block.runs {
            Runs::TheApp => true,
            Runs::Something => given.intersection(&read).count() >= 2,
            Runs::Others => false,
        };
        let code = ends
            .reads
            .iter()
            .filter(|r| is_own && given.contains(r.name.as_str()));
        let code = code.map(|r| (block.path.to_string(), top(&r.place.file).to_string()));
        ends.starts.extend(code);
        let inside = format!("{}/x", block.folder);
        let unit = packages
            .folder_of(inside.trim_start_matches('/'))
            .to_string();
        for (name, line) in block.names {
            // Nobody has two settings that differ in one letter, whoever reads the other one.
            // What is built here has a line for a name with another word too, and is no proof.
            let mut all = read.iter();
            // `SHOP_OLD_FOLDER`, when the code reads `SHOP_URL` and `SHOP_KEY`.
            let is_own_start = |name: &str| {
                let first = name.split('_').next();
                let own = read.iter().filter(|read| read.split('_').next() == first);
                own.count() >= 2
            };
            let is_like = |read: &&str| match near(read, name) {
                Some(Near::Slip) => true,
                Some(near) if block.is_built && block.runs != Runs::Others => {
                    is_other_order(read, name)
                        || (near <= Near::Similar
                            && read.split('_').next() == name.split('_').next())
                }
                _ => false,
            };
            let is_known = all.any(is_like)
                || (block.is_built && block.runs != Runs::Others && is_own_start(name));
            if !is_own && !is_known {
                let name = SettingName::read(name).filter(|_| block.runs == Runs::Something);
                ends.given.extend(name.map(|name| Set {
                    name,
                    kind: Kind::Started,
                    unit: unit.clone(),
                    place: at(block.path, line + 1),
                }));
                continue;
            }
            let place = at(block.path, line + 1);
            ends.handed.insert((place.file.clone(), place.line));
            if block.runs == Runs::TheApp || (block.is_built && !is_own) {
                // Without any code it is no proof.
                let line = (place.file.clone(), place.line);
                let has = match is_own {
                    true => block.has.clone(),
                    false => Vec::new(),
                };
                ends.own_starts.insert(line, has);
            }
            let is_right = |other: &&&str| read.contains(**other) && near(other, name).is_some();
            let kind = match given.iter().find(is_right) {
                Some(_) => Kind::StartedToo,
                None => Kind::Started,
            };
            if let Some(name) = SettingName::read(name).filter(|_| !is_for_others(name)) {
                let unit = unit.clone();
                found.push(Set {
                    name,
                    kind,
                    unit,
                    place,
                });
            }
        }
    }
    ends.sets.extend(found);
}

/// The settings that one program gets, whoever it is.
fn names_of(block: &Block<'_>) -> Vec<(SettingName, Place)> {
    let names = block.names.iter();
    let names = names.filter_map(|(name, line)| Some((SettingName::read(name)?, *line)));
    names
        .map(|(name, line)| (name, at(block.path, line + 1)))
        .collect()
}

/// The names of the project, as [`plain`] writes them: of the repository, of its packages, and of the
/// folder that holds the code.
pub(super) fn projects(repo: &RepoView<'_>, packages: &Packages) -> BTreeSet<String> {
    let last = |name: &str| {
        plain(
            name.trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(name),
        )
    };
    let mut found = BTreeSet::from([last(repo.spec)]);
    found.extend(packages.all().iter().map(|p| last(&p.name)));
    for (path, text) in repo.files {
        if path == "pyproject.toml" || path.ends_with("/pyproject.toml") {
            let mut names = text.lines().filter_map(|line| line.split_once('='));
            let name = names.find(|(key, _)| key.trim() == "name");
            found.extend(name.map(|(_, name)| plain(name)));
        }
        let folder = path.strip_suffix("/__init__.py");
        let folder = folder.map(|f| f.strip_prefix("src/").unwrap_or(f));
        found.extend(folder.filter(|f| !f.contains('/')).map(plain));
    }
    // A short name, or one that many projects share, shows nothing.
    found.retain(|name| name.len() >= 4 && !EVERYBODYS.contains(&name.as_str()));
    found
}

/// Whether an image has the name of the project: `ghcr.io/acme/shop:3`, `shop-worker`, and
/// `acme/shop/server` for `shop-server`.
pub(super) fn is_of(projects: &BTreeSet<String>, image: &str) -> bool {
    let whole = plain_image(image);
    let name = whole.rsplit('/').next().unwrap_or(whole);
    let start = whole
        .strip_suffix(name)
        .unwrap_or(whole)
        .trim_end_matches('/');
    let two = format!("{}{name}", start.rsplit('/').next().unwrap_or(start));
    let first = name.split(['-', '_']).next().unwrap_or(name);
    [name, first, &two]
        .iter()
        .any(|n| projects.contains(&plain(n)))
}

/// The folder at the top of the repository that a file lies in.
pub(super) fn top(path: &str) -> &str {
    path.split_once('/').map_or("", |(folder, _)| folder)
}

/// Whether a name begins with the word of a tool that many projects use.
pub(super) fn is_of_a_tool(name: &str) -> bool {
    let mut tools = OF_THE_SYSTEM.iter().filter(|word| word.ends_with('_'));
    tools.any(|word| name.starts_with(word))
}

fn is_of_the_system(name: &str) -> bool {
    OF_THE_SYSTEM
        .iter()
        .any(|known| match known.ends_with('_') {
            true => name.starts_with(known),
            false => name == *known || (*known == "PYTHON" && name.starts_with(known)),
        })
}

/// The keys of `"env"` at the top of the file, and of its `"build"`.
fn of_json(text: &str) -> Vec<Named<'_>> {
    let json: Option<serde_json::Value> = serde_json::from_str(text).ok();
    let Some(json) = json else {
        return Vec::new();
    };
    let all = [json.get("env"), json.pointer("/build/env")];
    let all = all.into_iter().flatten().filter_map(|env| env.as_object());
    let names: BTreeSet<&str> = all.flat_map(|env| env.keys().map(String::as_str)).collect();
    let mut found = Vec::new();
    for (i, line) in text.lines().enumerate() {
        for word in line.split('"') {
            let is_new = !found.iter().any(|(name, _)| *name == word);
            if is_new && names.contains(word) {
                found.push((word, i));
            }
        }
    }
    found
}

/// The names in the sections `[env]`, `[vars]` and `[build.environment]`.
fn of_toml(text: &str) -> Vec<Named<'_>> {
    let mut found = Vec::new();
    let mut is_inside = false;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if let Some(section) = line.strip_prefix('[') {
            let section = section.split(']').next().unwrap_or_default();
            is_inside = HOLDERS.contains(&section.rsplit('.').next().unwrap_or(section));
        } else if let (true, Some((name, _))) = (is_inside, line.split_once('=')) {
            found.push((name.trim().trim_matches(['"', '\'']), i));
        }
    }
    found
}

/// The names below `env:` and the like: `NAME: a`, `- name: NAME`, `- key: NAME` and `- NAME=a`.
fn of_yaml(text: &str) -> Vec<Named<'_>> {
    let mut found = Vec::new();
    let mut holder: Option<usize> = None;
    for (i, line) in text.lines().enumerate() {
        let inner = line.trim_start();
        if inner.is_empty() || inner.starts_with('#') {
            continue;
        }
        let depth = line.len() - inner.len();
        let entry = inner.strip_prefix("- ");
        let is_inside = |key: usize| depth > key || (entry.is_some() && depth == key);
        if !holder.is_some_and(is_inside) {
            let key = inner.trim_start_matches("- ").trim_end();
            let is_holder = key.strip_suffix(':').is_some_and(|k| HOLDERS.contains(&k));
            // `- env:` starts an entry, and what is in it stands deeper than the word.
            holder = is_holder.then(|| depth + inner.len() - inner.trim_start_matches("- ").len());
            continue;
        }
        let inner = entry.unwrap_or(inner).trim();
        let name = match inner.split_once(':') {
            Some(("name" | "key", name)) if entry.is_some() => name,
            Some((name, _)) if entry.is_none() => name,
            Some(_) => continue,
            None => inner.split('=').next().unwrap_or(inner),
        };
        found.push((name.trim().trim_matches(['"', '\'']), i));
    }
    found
}
