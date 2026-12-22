//! The Next.js apps of a repository and what can be asked for in each: its pages, its layouts,
//! its route handlers and its server actions, with their addresses.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::flow::{Id, Target, World};
use crate::extract::paths::is_test_path;
use crate::extract::resolver::directory_of;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Kind {
    Page,
    Layout,
    /// The HTTP method.
    Handler(String),
    /// The function's name.
    Action(String),
}

/// One thing a visitor can ask for.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub kind: Kind,
    pub func: Id,
    /// The addresses it is reached at. A server action has one for each page that uses it.
    pub addresses: Vec<String>,
    /// Folders from the app folder down, groups included (`(admin)`, `users`).
    pub folders: Vec<String>,
    /// Pages that use a server action.
    pub used_by: Vec<usize>,
    /// Whether these pages use this very action, and not only its file.
    pub used_by_name: bool,
}

/// A route file whose code gave no function to follow.
pub(super) struct Unread {
    pub file: usize,
    pub what: String,
}

pub(super) struct App {
    /// The folder of the app, `""` for the top of the repository.
    pub root: String,
    pub entries: Vec<Entry>,
    /// Layout file by the folder it stands in (repository path).
    pub layouts: HashMap<String, usize>,
    /// The files of the pages somebody signs in on.
    pub sign_in: Vec<usize>,
    pub unread: Vec<Unread>,
}

const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const CODE_ENDINGS: &[&str] = &["tsx", "ts", "jsx", "js", "mjs"];

fn is_code(path: &str) -> bool {
    !path.ends_with(".d.ts")
        && !path.contains("node_modules/")
        && !path.contains(".next/")
        && !is_test_path(path)
        && path
            .rsplit_once('.')
            .is_some_and(|(_, e)| CODE_ENDINGS.contains(&e))
}

/// The method of a handler that answers all of them with one function.
pub(super) const ANY_METHOD: &str = "any method";

/// Whether the repository holds a Next.js project at all.
pub(super) fn is_there_one(files: &[(String, String)]) -> bool {
    !roots(files).is_empty()
}

/// Folders that hold a Next.js project, deepest first.
fn roots(files: &[(String, String)]) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for (path, text) in files {
        if path.contains("node_modules/") || is_test_path(path) {
            continue;
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        // A damaged `package.json` still says `"next"`, so it is read as text here.
        let is_next = (name == "package.json" && text.contains("\"next\""))
            || name.starts_with("next.config.");
        if is_next {
            out.insert(directory_of(path).to_string());
        }
    }
    if out.is_empty() {
        // Without either, the gate itself says it: only Next.js runs this file.
        for (path, text) in files {
            let (dir, name) = (directory_of(path), path.rsplit('/').next().unwrap_or(path));
            if (name.starts_with("proxy.") || name.starts_with("middleware."))
                && is_code(path)
                && (text.contains("next/server") || text.contains("next-auth"))
            {
                let dir = dir.strip_suffix("/src").unwrap_or(dir);
                out.insert(if dir == "src" { "" } else { dir }.to_string());
            }
        }
    }
    let mut out: Vec<String> = out.into_iter().collect();
    out.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    out
}

fn below<'p>(root: &str, path: &'p str) -> Option<&'p str> {
    if root.is_empty() {
        Some(path)
    } else {
        path.strip_prefix(root)?.strip_prefix('/')
    }
}

/// Every app of the repository with what can be asked for in it.
pub(super) fn find(world: &World<'_>, files: &[(String, String)]) -> Vec<App> {
    let roots = roots(files);
    let mut apps: Vec<App> = roots
        .iter()
        .map(|r| App {
            root: r.clone(),
            entries: Vec::new(),
            layouts: HashMap::new(),
            sign_in: Vec::new(),
            unread: Vec::new(),
        })
        .collect();
    let mut actions: Vec<(Option<usize>, usize)> = Vec::new();
    for (i, (path, text)) in files.iter().enumerate() {
        if !is_code(path) {
            continue;
        }
        let owner = roots.iter().position(|r| below(r, path).is_some());
        if text.contains("use server") {
            actions.push((owner, i));
        }
        if let Some(a) = owner {
            if let Some(rest) = below(&roots[a], path) {
                read_route(world, &mut apps[a], i, rest);
            }
        }
    }
    let action_files: HashSet<usize> = actions.iter().map(|(_, f)| *f).collect();
    for (a, app) in apps.iter_mut().enumerate() {
        let users = page_reach(world, app);
        let by_action = action_users(world, &users, &action_files);
        for &(owner, file) in &actions {
            let used_by = users.get(&file).cloned().unwrap_or_default();
            if owner == Some(a) || (owner.is_none() && !used_by.is_empty()) {
                read_actions(world, app, file, &used_by, &by_action);
            }
        }
        app.entries.sort_by(|x, y| {
            (world.path(x.func.0), world.func(x.func).line)
                .cmp(&(world.path(y.func.0), world.func(y.func).line))
        });
    }
    apps.retain(|a| !a.entries.is_empty() || !a.unread.is_empty());
    apps.sort_by(|a, b| a.root.cmp(&b.root));
    apps
}

/// The address of the folders below `app/`, or `None` for a private folder (`_lib`).
fn address_of(folders: &[&str]) -> Option<String> {
    let mut out = String::new();
    for f in folders {
        if f.starts_with('_') {
            return None;
        }
        if f.starts_with('@') || (f.starts_with('(') && f.ends_with(')')) {
            continue;
        }
        // `(.)photo`, `(..)photo`: an intercepted route shows the address after the brackets.
        let shown = f.rsplit(')').next().unwrap_or(f);
        out.push('/');
        out.push_str(shown);
    }
    Some(if out.is_empty() { "/".to_string() } else { out })
}

fn read_route(world: &World<'_>, app: &mut App, file: usize, rest: &str) {
    let rest = rest.strip_prefix("src/").unwrap_or(rest);
    let mut parts: Vec<&str> = rest.split('/').collect();
    let Some(name) = parts.pop() else { return };
    // `[...step].ts` has dots in its name.
    let stem = match name.rfind(']') {
        Some(end) if name.starts_with('[') => &name[..=end],
        _ => name.split('.').next().unwrap_or(name),
    };
    if parts.first() == Some(&"app") {
        // `route.helpers.ts` stands beside a route and is none.
        if name.rsplit_once('.').map(|(whole, _)| whole) != Some(stem) {
            return;
        }
        let folders = &parts[1..];
        let kind = match stem {
            "page" => Kind::Page,
            "layout" => Kind::Layout,
            "route" => Kind::Handler(String::new()),
            _ => return,
        };
        let Some(address) = address_of(folders) else {
            return;
        };
        let folders: Vec<String> = folders.iter().map(|f| (*f).to_string()).collect();
        if kind == Kind::Layout {
            app.layouts
                .insert(directory_of(world.path(file)).to_string(), file);
        }
        if kind == Kind::Page && super::gate::is_sign_in_page(&address) {
            app.sign_in.push(file);
        }
        if world.in_browser(file) {
            return;
        }
        if let Kind::Handler(_) = kind {
            // One function for every method is one place.
            let mut by_func: Vec<(Id, String)> = Vec::new();
            for m in METHODS {
                if let Target::Func(func) = world.export(file, m) {
                    match by_func.iter_mut().find(|(f, _)| *f == func) {
                        Some((_, method)) => *method = ANY_METHOD.to_string(),
                        None => by_func.push((func, (*m).to_string())),
                    }
                }
            }
            let any = !by_func.is_empty();
            app.entries
                .extend(by_func.into_iter().map(|(func, method)| Entry {
                    kind: Kind::Handler(method),
                    func,
                    addresses: vec![address.clone()],
                    folders: folders.clone(),
                    used_by: Vec::new(),
                    used_by_name: false,
                }));
            if !any && world.facts(file).is_none_or(|f| f.damaged) {
                app.unread.push(Unread {
                    file,
                    what: format!("`{address}`"),
                });
            }
            return;
        }
        push_page(world, app, file, "default", kind, address, folders);
    } else if parts.first() == Some(&"pages") {
        if stem.starts_with('_') {
            return;
        }
        let mut folders: Vec<&str> = parts[1..].to_vec();
        let is_api = folders.first() == Some(&"api");
        let shown: Vec<String> = folders.iter().map(|f| (*f).to_string()).collect();
        if stem != "index" {
            folders.push(stem);
        }
        let Some(address) = address_of(&folders) else {
            return;
        };
        if is_api {
            push_page(
                world,
                app,
                file,
                "default",
                Kind::Handler(ANY_METHOD.to_string()),
                address,
                shown,
            );
        } else if world
            .facts(file)
            .is_some_and(|f| f.exports.contains_key("getServerSideProps"))
        {
            push_page(
                world,
                app,
                file,
                "getServerSideProps",
                Kind::Page,
                address,
                shown,
            );
        }
    }
}

fn push_page(
    world: &World<'_>,
    app: &mut App,
    file: usize,
    export: &str,
    kind: Kind,
    address: String,
    folders: Vec<String>,
) {
    match world.export(file, export) {
        Target::Func(func) => app.entries.push(Entry {
            kind,
            func,
            addresses: vec![address],
            folders,
            used_by: Vec::new(),
            used_by_name: false,
        }),
        _ if world.facts(file).is_none_or(|f| f.damaged) => app.unread.push(Unread {
            file,
            what: format!("`{address}`"),
        }),
        _ => {}
    }
}

/// File to the pages whose code loads it, directly or through other files.
fn page_reach(world: &World<'_>, app: &App) -> HashMap<usize, Vec<usize>> {
    let mut pages: Vec<usize> = app
        .entries
        .iter()
        .filter(|e| matches!(e.kind, Kind::Page | Kind::Layout))
        .map(|e| e.func.0)
        .collect();
    // A page that runs in the browser is no entry of its own and still uses actions.
    pages.extend((0..world.len()).filter(|&f| {
        is_code(world.path(f))
            && world
                .path(f)
                .rsplit('/')
                .next()
                .is_some_and(|n| n.starts_with("page."))
            && below(&app.root, world.path(f)).is_some()
            && world.in_browser(f)
    }));
    pages.sort_unstable();
    pages.dedup();
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut loads: HashMap<usize, Vec<usize>> = HashMap::new();
    for page in pages {
        let mut seen = HashSet::new();
        let mut stack = vec![page];
        while let Some(f) = stack.pop() {
            if !seen.insert(f) {
                continue;
            }
            out.entry(f).or_default().push(page);
            stack.extend(loads.entry(f).or_insert_with(|| world.loads(f)).iter());
        }
    }
    out.into_iter().collect()
}

/// Every action that a page uses by its name, with those pages. One file often holds the actions
/// of an open page beside those of a closed one.
fn action_users(
    world: &World<'_>,
    users: &HashMap<usize, Vec<usize>>,
    action_files: &HashSet<usize>,
) -> HashMap<Id, Vec<usize>> {
    let mut out: HashMap<Id, Vec<usize>> = HashMap::new();
    for (&file, pages) in users {
        let Some(facts) = world.facts(file) else {
            continue;
        };
        for local in facts.imports.keys() {
            if let Target::Func(id) = world.top_level(file, local) {
                if action_files.contains(&id.0) {
                    out.entry(id).or_default().extend(pages);
                }
            }
        }
    }
    for pages in out.values_mut() {
        pages.sort_unstable();
        pages.dedup();
    }
    out
}

/// The addresses of the pages in `used_by`.
pub(super) fn addresses_of(world: &World<'_>, app: &App, used_by: &[usize]) -> Vec<String> {
    let mut out: Vec<String> = used_by
        .iter()
        .filter_map(|&p| app.entries.iter().find(|e| e.func.0 == p))
        .flat_map(|e| e.addresses.clone())
        .collect();
    out.extend(used_by.iter().filter_map(|&p| {
        let rest = below(&app.root, world.path(p))?;
        let rest = rest
            .strip_prefix("src/")
            .unwrap_or(rest)
            .strip_prefix("app/")?;
        let parts: Vec<&str> = rest.split('/').collect();
        address_of(&parts[..parts.len() - 1])
    }));
    out
}

fn read_actions(
    world: &World<'_>,
    app: &mut App,
    file: usize,
    file_used_by: &[usize],
    by_action: &HashMap<Id, Vec<usize>>,
) {
    let Some(facts) = world.facts(file) else {
        return;
    };
    let path = world.path(file);
    let own_folder = below(&app.root, path)
        .map(|r| r.strip_prefix("src/").unwrap_or(r))
        .and_then(|r| r.strip_prefix("app/"))
        .map(|r| directory_of(r).to_string());
    let folders: Vec<String> = own_folder
        .iter()
        .flat_map(|f| f.split('/'))
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect();
    // An exported action that says "use server" once more inside is one action.
    let mut seen: HashSet<Id> = HashSet::new();
    let mut push = |name: &str, func: Id| {
        if !seen.insert(func) {
            return;
        }
        let named = by_action.get(&func);
        let used_by = named.map_or(file_used_by, Vec::as_slice).to_vec();
        let mut addresses = addresses_of(world, app, &used_by);
        if addresses.is_empty() && own_folder.is_some() {
            let parts: Vec<&str> = folders
                .iter()
                .map(String::as_str)
                .filter(|f| !f.starts_with('_'))
                .collect();
            addresses.extend(address_of(&parts));
        }
        addresses.sort();
        addresses.dedup();
        app.entries.push(Entry {
            kind: Kind::Action(name.to_string()),
            func,
            addresses,
            folders: folders.clone(),
            used_by,
            used_by_name: named.is_some(),
        });
    };
    if facts.use_server {
        let mut names: Vec<&String> = facts.exports.keys().collect();
        names.sort();
        for name in names {
            if let Target::Func(func) = world.export(file, name) {
                push(name, func);
            }
        }
    }
    for (i, f) in facts.funcs.iter().enumerate() {
        if f.inline_action {
            push(&f.name, (file, i));
        }
    }
}
