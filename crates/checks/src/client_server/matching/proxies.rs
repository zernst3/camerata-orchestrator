//! Where the development server sends what it does not answer itself: `server.proxy` of Vite and
//! `"proxy"` in `package.json` with Create React App.

use std::collections::HashMap;

use crate::client_server::address::{Address, Segment};
use crate::client_server::server::next::is_named;
use crate::client_server::server::packages::{Package, Packages};
use crate::client_server::server::routers::is_dev_proxy;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program};
use crate::client_server::text::{Piece, Reader};

#[derive(Debug)]
struct Rule {
    /// The start of the paths it takes.
    start: String,
    /// `None` when it is not shown where they go.
    to: Option<Address>,
    /// It takes its own start off the path.
    strips: bool,
}

/// The proxy of one package. `None` when it is there and not read.
type Proxy = Option<Vec<Rule>>;

#[derive(Debug, Default)]
pub(super) struct Proxies(HashMap<String, Proxy>);

/// Where one path goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Sent {
    /// To this address, which holds the whole path.
    To(Address),
    /// The proxy does not take it.
    Not,
    NotShown,
}

impl Proxies {
    pub(super) fn read(program: &Program<'_>, packages: &Packages) -> Self {
        let mut all: HashMap<String, Proxy> = packages
            .all()
            .iter()
            .filter_map(|p| Some((p.folder.clone(), of_package(p)?)))
            .collect();
        for (file, _) in program.files() {
            let path = program.path(file);
            let folder = packages.folder_of(path).to_string();
            if is_dev_proxy(path) {
                all.insert(folder, None);
            } else if is_named(path, "vite.config") {
                if let Some(proxy) = of_vite(program, file) {
                    all.insert(folder, proxy);
                }
            }
        }
        Proxies(all)
    }

    pub(super) fn sends(&self, folder: &str, path: &[Segment]) -> Sent {
        let Some(proxy) = self.0.get(folder) else {
            return Sent::Not;
        };
        let Some(rules) = proxy else {
            return Sent::NotShown;
        };
        let (shown, is_whole) = leading_text(path);
        for rule in rules {
            if rule.start.starts_with('^') {
                return Sent::NotShown;
            }
            if !shown.starts_with(&rule.start) {
                // The hole may hold the rest of the start.
                if !is_whole && rule.start.starts_with(&shown) {
                    return Sent::NotShown;
                }
                continue;
            }
            let Some(to) = &rule.to else {
                return Sent::NotShown;
            };
            let taken = if rule.strips {
                rule.start.split('/').filter(|s| !s.is_empty()).count()
            } else {
                0
            };
            let mut to = to.clone();
            to.path.extend(path.iter().skip(taken).cloned());
            return Sent::To(to);
        }
        Sent::Not
    }
}

/// `/api/orders` of `/api/orders/${id}`, and whether that is all of it.
fn leading_text(path: &[Segment]) -> (String, bool) {
    let mut text = String::new();
    for segment in path {
        text.push('/');
        match segment {
            Segment::Text(t) => text.push_str(t),
            Segment::Hole { before } => {
                text.push_str(before);
                return (text, false);
            }
        }
    }
    (text, true)
}

fn of_package(package: &Package) -> Option<Proxy> {
    let to = package.proxy.as_ref()?;
    Some(Some(vec![Rule {
        start: "/".to_string(),
        to: Some(Address::read(&[Piece::Text(to.clone())])),
        strips: false,
    }]))
}

/// The value of `proxy` below `server` in the settings of Vite.
fn of_vite(program: &Program<'_>, file: FileId) -> Option<Proxy> {
    let module = program.module(file)?;
    let tree = &module.tree;
    let key = |pair: NodeId| tree.child(pair, "key").map(|k| plain_key(tree.text(k)));
    let mut found = tree
        .subtree(tree.root())
        .filter(|n| tree.is(*n, "pair") && key(*n) == Some("proxy"))
        .filter(|n| {
            let around = tree.parent(tree.parent(*n));
            // `preview.proxy` is another server.
            tree.is(around, "pair") && key(around) == Some("server")
                || tree.is(around, "variable_declarator")
        });
    let first = found.next();
    let written = tree.text(tree.root()).contains("proxy");
    let (Some(pair), None) = (first, found.next()) else {
        // Written in a form that is not read, such as `proxy` taken from another file.
        return written.then_some(None);
    };
    let here = |node| At { file, node };
    let value = here(module.bare(tree.child(pair, "value")?));
    let object = match program.value(value) {
        crate::client_server::syntax::Value::Code(at) if program.kind(at) == "object" => at,
        _ => return Some(None),
    };
    let module = program.module(object.file)?;
    let tree = &module.tree;
    let mut rules = Vec::new();
    for member in tree.children(object.node) {
        if tree.is(member, "comment") {
            continue;
        }
        let name = tree.child(member, "key");
        let (Some(name), Some(value)) = (name, tree.child(member, "value")) else {
            return Some(None);
        };
        if !tree.is(name, "string") && !tree.is(name, "property_identifier") {
            return Some(None);
        }
        let value = At {
            file: object.file,
            node: module.bare(value),
        };
        let start = plain_key(tree.text(name)).to_string();
        let (to, strips) = target(program, value, &start);
        rules.push(Rule { start, to, strips });
    }
    Some(Some(rules))
}

/// The address behind `"http://localhost:3001"` or `{ target, rewrite }`.
fn target(program: &Program<'_>, value: At, start: &str) -> (Option<Address>, bool) {
    let Some(module) = program.module(value.file) else {
        return (None, false);
    };
    let tree = &module.tree;
    let here = |node| At {
        file: value.file,
        node,
    };
    let mut target = value;
    let mut strips = false;
    if tree.is(value.node, "object") {
        let mut found = None;
        for member in tree.children(value.node) {
            let name = tree.child(member, "key").or(tree.child(member, "name"));
            match name.map(|n| plain_key(tree.text(n))) {
                Some("target") => found = tree.child(member, "value"),
                Some("rewrite") if takes_off(tree.text(member), start) => strips = true,
                Some("changeOrigin" | "secure" | "ws" | "timeout" | "proxyTimeout" | "headers") => {
                }
                None if tree.is(member, "comment") => {}
                // `bypass`, `configure`, `router` and a `rewrite` of another kind.
                _ => return (None, false),
            }
        }
        let Some(found) = found else {
            return (None, false);
        };
        target = here(found);
    }
    let texts = Reader::new(program).read(target);
    match texts.as_slice() {
        [only] => (Some(Address::read(only)), strips),
        _ => (None, false),
    }
}

/// `(path) => path.replace(/^\/api/, "")`.
fn takes_off(rewrite: &str, start: &str) -> bool {
    let Some((_, given)) = rewrite.split_once(".replace(") else {
        return false;
    };
    let Some((pattern, with)) = given.split_once(',') else {
        return false;
    };
    let plain = pattern
        .trim()
        .trim_start_matches("/^")
        .trim_end_matches('/')
        .replace("\\/", "/");
    let is_plain = pattern.trim().starts_with("/^") && plain == start;
    let with = with.trim();
    is_plain
        && ["\"\")", "'')", "``)"]
            .iter()
            .any(|end| with.trim_end_matches(',').trim() == *end)
}
