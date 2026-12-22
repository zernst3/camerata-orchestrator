//! The front gate of a Next.js app: `proxy.ts` (`middleware.ts` before version 16). Whether it
//! looks at who is asking at all, and for which addresses it does.

use std::collections::HashSet;

use regex::Regex;
use tree_sitter::Node;

use super::flow::{Class, Id, Target, World};
use super::words;
use crate::extract::ecma_walk::{descendants, named_children, parse_path, text, unquote};

/// Whether the gate looks at an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cover {
    Yes,
    No,
    /// The code does not show it.
    Unclear,
}

pub(super) struct Gate {
    pub file: usize,
    pub line: usize,
    /// `None` when the file names no `matcher`: it then runs for every address.
    matcher: Option<Vec<Option<Pattern>>>,
    guarded: Vec<Named>,
    open: Vec<Named>,
    unclear: Vec<Named>,
    /// The code decides by something that is not a list of addresses (a regular expression).
    unread_condition: bool,
    /// Set when the file could not be followed, with the reason.
    pub unread: Option<String>,
}

/// One `matcher` entry: an address must match `is` and none of `not`.
struct Pattern {
    is: Regex,
    not: Vec<Regex>,
}

const NAMES: &[&str] = &["proxy", "middleware"];
const ENDINGS: &[&str] = &["ts", "js", "tsx", "jsx", "mjs"];
/// Wrappers and defaults of auth packages that turn the signed out away without more code.
const REFUSING_WRAPPERS: &[&str] = &[
    "withAuth",
    "authkitMiddleware",
    "authMiddleware",
    "withMiddlewareAuthRequired",
    "default",
    "auth",
];

impl Gate {
    /// The gate of the app in folder `root`, when it has one that looks at who is asking (or one
    /// that could not be read).
    pub(super) fn find(world: &World<'_>, root: &str) -> Option<Self> {
        let at = |p: String| world.file(p.trim_start_matches('/'));
        let file = ["", "src/"].iter().find_map(|sub| {
            NAMES.iter().find_map(|name| {
                ENDINGS
                    .iter()
                    .find_map(|end| at(format!("{root}/{sub}{name}.{end}")))
            })
        })?;
        let mut gate = Gate {
            file,
            line: 1,
            matcher: None,
            guarded: Vec::new(),
            open: Vec::new(),
            unclear: Vec::new(),
            unread_condition: false,
            unread: None,
        };
        let Some(facts) = world.facts(file) else {
            gate.unread = Some("its code could not be read".to_string());
            return Some(gate);
        };
        let target = NAMES
            .iter()
            .chain(&["default"])
            .find(|n| facts.exports.contains_key(**n))
            .map(|n| world.export(file, n));
        gate.read_matcher(world);
        match target {
            Some(Target::External { specifier, .. }) if words::is_auth_package(&specifier) => {
                Some(gate)
            }
            Some(Target::Func(id)) => {
                if id.0 == file {
                    gate.line = world.func(id).line.max(1);
                }
                let asks = |f, i| match world.class(f, i) {
                    Class::Enforce => true,
                    Class::Lookup => is_sign_in_code(world, f, i),
                    _ => false,
                };
                let reads = |f, i| matches!(world.class(f, i), Class::Lookup | Class::Credential);
                // A cookie may as well say where somebody came from.
                let is_about_sign_in = |f, i: usize| {
                    let call = &world.func(f).calls[i];
                    let text = call.args_text.to_ascii_lowercase();
                    let is_proof = matches!(world.class(f, i), Class::Credential)
                        && PROOF.iter().any(|p| text.contains(p))
                        || call
                            .strings
                            .first()
                            .is_some_and(|s| words::is_credential_header(s) && s != "cookie");
                    is_proof
                        || text.contains("401")
                        || text.contains("403")
                        || (matches!(call.last(), "redirect" | "rewrite" | "URL")
                            && SIGN_IN.iter().any(|p| text.contains(p)))
                };
                let refuses = |f, i: usize| {
                    let call = &world.func(f).calls[i];
                    matches!(world.class(f, i), Class::Enforce)
                        || matches!(call.last(), "redirect" | "protect" | "redirectToSignIn")
                        || call.args_text.contains("401")
                        || call.args_text.contains("403")
                        || (REFUSING_WRAPPERS.contains(&call.last())
                            && matches!(world.class(f, i), Class::Lookup))
                };
                if world.reaches(id, &|f, i| {
                    makes(world, f, i, "clerkMiddleware") && signed_out(world, f) == Signed::Unclear
                }) {
                    gate.unread = Some(
                        "it asks who somebody is, and the code does not show whether it turns the signed out away"
                            .to_string(),
                    );
                    return Some(gate);
                }
                let is_auth =
                    world.is_auth_instance(id) && signed_out(world, id) == Signed::TurnedAway;
                let is_asking = || {
                    world.reaches(id, &asks)
                        || (world.reaches(id, &reads) && world.reaches(id, &is_about_sign_in))
                };
                if is_auth || (world.reaches(id, &refuses) && is_asking()) {
                    gate.read_conditions(world, id);
                    return Some(gate);
                }
                let why = std::cell::RefCell::new(None);
                world.reaches(id, &|f, i| match world.class(f, i) {
                    Class::Maybe(reason) => {
                        why.replace(Some(reason.to_string()));
                        true
                    }
                    _ => false,
                });
                why.into_inner().map(|reason| {
                    gate.unread = Some(reason);
                    gate
                })
            }
            Some(Target::Missing { name, from }) => {
                gate.unread = Some(format!(
                    "it takes `{name}` from `{from}`, and that code is not in what was inspected"
                ));
                Some(gate)
            }
            _ if facts.damaged => {
                gate.unread = Some("its code could not be read to the end".to_string());
                Some(gate)
            }
            _ => None,
        }
    }

    /// The file's name as Next.js calls it.
    pub(super) fn word(&self, world: &World<'_>) -> &'static str {
        if world
            .path(self.file)
            .rsplit('/')
            .next()
            .unwrap_or("")
            .starts_with("proxy.")
        {
            "proxy"
        } else {
            "middleware"
        }
    }

    /// Whether the gate turns the signed out away from `address`.
    pub(super) fn covers(&self, address: &str) -> Cover {
        if self.unread.is_some() {
            return Cover::Unclear;
        }
        if let Some(patterns) = &self.matcher {
            let mut unread = false;
            let matched = patterns.iter().any(|p| match p {
                Some(p) => p.is.is_match(address) && !p.not.iter().any(|n| n.is_match(address)),
                None => {
                    unread = true;
                    false
                }
            });
            if !matched {
                return if unread { Cover::Unclear } else { Cover::No };
            }
        }
        // The longest address that fits says most about this one.
        let longest = |list: &[Named]| {
            list.iter()
                .filter(|p| p.is.is_match(address))
                .map(|p| p.weight)
                .max()
        };
        match (longest(&self.open), longest(&self.guarded)) {
            (Some(open), Some(guarded)) if open == guarded => return Cover::Unclear,
            (open, guarded) if open > guarded => return Cover::No,
            (_, Some(_)) => return Cover::Yes,
            _ => {}
        }
        if longest(&self.unclear).is_some() || self.unread_condition {
            return Cover::Unclear;
        }
        if self.guarded.is_empty() {
            Cover::Yes
        } else {
            Cover::No
        }
    }

    fn read_matcher(&mut self, world: &World<'_>) {
        let (path, source) = (world.path(self.file), world.source(self.file));
        let Some(tree) = parse_path(path, source) else {
            return;
        };
        let config = descendants(tree.root_node()).into_iter().find(|n| {
            n.kind() == "variable_declarator"
                && n.child_by_field_name("name")
                    .is_some_and(|x| matches!(text(x, source), "config" | "proxyConfig"))
        });
        let Some(value) = config.and_then(|c| pair_value(c, "matcher", source)) else {
            return;
        };
        let entries = if value.kind() == "array" {
            named_children(value)
        } else {
            vec![value]
        };
        self.matcher = Some(
            entries
                .into_iter()
                .map(|e| {
                    let e = if e.kind() == "object" {
                        pair_value(e, "source", source)?
                    } else {
                        e
                    };
                    let plain = e.kind() == "string"
                        || (e.kind() == "template_string"
                            && !descendants(e)
                                .iter()
                                .any(|n| n.kind() == "template_substitution"));
                    if !plain {
                        return None;
                    }
                    Pattern::read(&unquote(text(e, source)).replace("\\\\", "\\"))
                })
                .collect(),
        );
    }

    /// Read which addresses the gate's own code lets through or stops, in every file it uses.
    fn read_conditions(&mut self, world: &World<'_>, id: super::flow::Id) {
        let files = std::cell::RefCell::new(HashSet::from([self.file, id.0]));
        world.reaches(id, &|f, _| {
            files.borrow_mut().insert(f.0);
            false
        });
        let reached = files.into_inner();
        // A list of addresses in a file of its own has no function to reach: only the names
        // that the gate takes from there are read.
        let mut lists: Vec<(usize, Option<String>)> = Vec::new();
        for &file in &reached {
            lists.push((file, None));
            let imports = world
                .facts(file)
                .into_iter()
                .flat_map(|f| f.imports.values());
            for (specifier, name) in imports {
                if let Target::Func(at) = world.import(file, specifier, name, 0) {
                    if !reached.contains(&at.0) && world.func(at).is_value {
                        lists.push((at.0, Some(world.func(at).name.clone())));
                    }
                }
            }
        }
        lists.sort_unstable();
        lists.dedup();
        for (file, only) in lists {
            let (path, source) = (world.path(file), world.source(file));
            let Some(tree) = parse_path(path, source) else {
                continue;
            };
            let root = tree.root_node();
            let nodes = match &only {
                None => descendants(root),
                Some(name) => descendants(root)
                    .into_iter()
                    .find(|n| {
                        n.kind() == "variable_declarator"
                            && n.child_by_field_name("name")
                                .is_some_and(|t| text(t, source) == name)
                    })
                    .map(descendants)
                    .unwrap_or_default(),
            };
            for node in nodes {
                match node.kind() {
                    "string" => {
                        let value = unquote(text(node, source));
                        if value.starts_with('/') {
                            self.read_address(node, value, root, source);
                        }
                    }
                    "regex" => {
                        let Some(says) = polarity(node, root, source) else {
                            continue;
                        };
                        match Named::of_expression(text(node, source)) {
                            Some(named) => self.list(says).push(named),
                            None => self.unread_condition = true,
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn read_address(&mut self, node: Node<'_>, value: &str, root: Node<'_>, source: &str) {
        let Some(says) = polarity(node, root, source) else {
            return;
        };
        let start = value.split(['(', ':', '*', '?']).next().unwrap_or(value);
        let says = if is_sign_in_address(start) {
            Says::Open
        } else {
            says
        };
        match Named::of_text(value) {
            Some(named) => self.list(says).push(named),
            None => self.unread_condition = true,
        }
    }

    fn list(&mut self, says: Says) -> &mut Vec<Named> {
        match says {
            Says::Guarded => &mut self.guarded,
            Says::Open => &mut self.open,
            Says::Unclear => &mut self.unclear,
        }
    }
}

/// Whether `address` is `prefix` or lies below it. `/` alone means the first page only.
/// An address, or a group of them, that the gate's own code names.
struct Named {
    is: Regex,
    /// How much of it is plain text. The one that says most counts.
    weight: usize,
}

impl Named {
    /// `'/dashboard'` with everything below it, `'/events/:id'` and `'/dashboard(.*)'`.
    fn of_text(value: &str) -> Option<Self> {
        let value = match value.split_once('?') {
            Some((path, _)) if !path.contains('(') && !path.contains(':') => path,
            _ => value,
        };
        let changes = value.find(['(', ':', '*']);
        let is = match changes {
            Some(_) => {
                Pattern::read(&value.replace("/*", "/(.*)"))
                    .filter(|p| p.not.is_empty())?
                    .is
            }
            None => {
                let plain = value.trim_end_matches('/');
                let end = if plain.is_empty() { "/$" } else { "(?:/|$)" };
                Regex::new(&format!("^{}{end}", regex::escape(plain))).ok()?
            }
        };
        Some(Named {
            is,
            weight: plain_text(value),
        })
    }

    /// `/^\/admin/`: JavaScript and this reader agree on all but looking ahead and behind.
    fn of_expression(literal: &str) -> Option<Self> {
        let (body, _flags) = literal.strip_prefix('/')?.rsplit_once('/')?;
        let body = body.replace("\\/", "/");
        Some(Named {
            is: Regex::new(&body).ok()?,
            weight: plain_text(&body),
        })
    }
}

/// The letters of an address that stand for themselves.
fn plain_text(value: &str) -> usize {
    value
        .split('/')
        .filter(|s| !s.starts_with(':'))
        .flat_map(str::chars)
        .filter(|c| c.is_alphanumeric())
        .count()
}

/// What a cookie with a proof of who somebody is has in its name.
const PROOF: &[&str] = &[
    "session", "token", "auth", "jwt", "sid", "user", "login", "logged", "account", "sb-",
    "access", "member",
];
/// What the address of a sign in page has in it.
const SIGN_IN: &[&str] = &[
    "login", "signin", "sign-in", "sign_in", "log-in", "auth", "signup", "sign-up", "register",
];

/// Whether a call asks a sign in package or the sign in of a hosted service.
fn is_sign_in_code(world: &World<'_>, id: Id, index: usize) -> bool {
    let call = &world.func(id).calls[index];
    words::is_lookup_method(&call.path)
        || match world.target(id, call) {
            Target::External { specifier, .. } => {
                words::is_auth_package(&specifier)
                    && (!makes(world, id, index, "clerkMiddleware")
                        || signed_out(world, id) == Signed::TurnedAway)
            }
            // `auth()` of next-auth asks, a middleware kept under a name does what it does.
            Target::Func(f) => {
                world.is_auth_instance(f)
                    && (!(0..world.func(f).calls.len())
                        .any(|i| makes(world, f, i, "clerkMiddleware"))
                        || signed_out(world, f) == Signed::TurnedAway)
            }
            _ => false,
        }
}

/// What a proxy made by a sign in package does with somebody who is signed out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signed {
    TurnedAway,
    /// `clerkMiddleware()` and `export { auth as proxy }` find out who is asking and let
    /// everybody on, unless their settings say otherwise.
    LetOn,
    /// It asks who somebody is, and what follows from it is not plain.
    Unclear,
}

fn makes(world: &World<'_>, id: Id, index: usize, wanted: &str) -> bool {
    matches!(world.target(id, &world.func(id).calls[index]), Target::External { specifier, name }
        if words::is_auth_package(&specifier)
            && (name == wanted
                || (name == "default" && specifier == "next-auth" && wanted == "NextAuth")))
}

fn signed_out(world: &World<'_>, id: Id) -> Signed {
    let any = |wanted: &str| (0..world.func(id).calls.len()).any(|i| makes(world, id, i, wanted));
    if any("clerkMiddleware") {
        let turns_away = world.reaches(id, &|f, i| {
            let call = &world.func(f).calls[i];
            let text = call.args_text.to_ascii_lowercase();
            matches!(
                call.last(),
                "protect" | "redirectToSignIn" | "redirectToSignUp"
            ) || text.contains("401")
                || text.contains("403")
                || (matches!(call.last(), "redirect" | "rewrite" | "URL")
                    && SIGN_IN.iter().any(|p| text.contains(p)))
        });
        if turns_away {
            return Signed::TurnedAway;
        }
        let asks = world.reaches(id, &|f, i| world.func(f).calls[i].root() == "auth");
        return if asks { Signed::Unclear } else { Signed::LetOn };
    }
    if any("NextAuth") {
        let mut files = vec![id.0];
        let mut next = 0;
        while let Some(&file) = files.get(next) {
            next += 1;
            if world.source(file).contains("authorized") {
                return Signed::TurnedAway;
            }
            for more in world.loads(file) {
                if !files.contains(&more) {
                    files.push(more);
                }
            }
        }
        return Signed::LetOn;
    }
    Signed::TurnedAway
}

/// The page where somebody signs in or up. A page about OAuth clients is none.
pub(super) fn is_sign_in_page(address: &str) -> bool {
    is_sign_in_address(address)
        && !address
            .split('/')
            .any(|s| matches!(s, "oauth" | "callback" | "verify" | "confirm" | "session"))
}

/// The addresses a sign in flow needs open: `/login`, `/api/auth/callback`.
pub(super) fn is_sign_in_address(address: &str) -> bool {
    const STEPS: &[&str] = &[
        "login",
        "log-in",
        "signin",
        "sign-in",
        "signup",
        "sign-up",
        "register",
        "logout",
        "log-out",
        "signout",
        "sign-out",
        "forgot-password",
        "reset-password",
        "verify-email",
        "callback",
        "oauth",
        "magic-link",
    ];
    /// Steps of signing in when they stand alone, and anything else below another address:
    /// `/verify` and `/orders/verify`.
    const ALONE: &[&str] = &["verify", "confirm", "session", "csrf"];
    /// The beginning of a step below an `auth` folder.
    const BELOW_AUTH: &[&str] = &[
        "[",
        "verif",
        "confirm",
        "session",
        "csrf",
        "join",
        "resend",
        "unlock",
        "saml",
        "sso",
        "token",
        "userinfo",
        "authorize",
        "otp",
        "2fa",
        "mfa",
        "two-factor",
        "totp",
        "passkey",
        "webauthn",
        "magic",
        "invit",
        "accept",
        "email",
        "password",
        "forgot",
        "reset",
        "refresh",
        "provider",
        "error",
        "social",
        "google",
        "github",
        "jwks",
        "exchange",
        "code",
        "new-",
        "check-email",
        "complete",
    ];
    let parts: Vec<&str> = address
        .split('/')
        .filter(|s| !s.is_empty())
        .skip_while(|s| *s == "api")
        .collect();
    let auth = parts.iter().position(|p| *p == "auth");
    parts.iter().any(|p| STEPS.contains(p))
        || (parts.len() == 1 && ALONE.contains(&parts[0]))
        || auth.is_some_and(|a| {
            let below = &parts[a + 1..];
            below.is_empty()
                || below
                    .iter()
                    .any(|p| BELOW_AUTH.iter().any(|b| p.starts_with(b)))
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Says {
    Guarded,
    Open,
    Unclear,
}

/// What a name says about the addresses under it.
fn by_name(name: &str) -> Option<Says> {
    let n = name.to_ascii_lowercase();
    let has = |list: &[&str]| list.iter().any(|w| n.contains(w));
    if has(&[
        "public",
        "open",
        "allow",
        "skip",
        "exclude",
        "ignore",
        "unauth",
        "guest",
        "bypass",
        "authroute",
        "authpage",
        "authpath",
        "loginroute",
        "onauth",
        "whitelist",
        "unprotected",
    ]) {
        return Some(Says::Open);
    }
    has(&[
        "protect",
        "private",
        "secure",
        "guard",
        "authenticated",
        "restricted",
        "requires",
        "member",
    ])
    .then_some(Says::Guarded)
}

/// What an address literal is used for, or `None` when it is no condition (a redirect target).
fn polarity(node: Node<'_>, root: Node<'_>, source: &str) -> Option<Says> {
    let mut negated = false;
    let mut compared = node.kind() == "regex";
    let mut child = node;
    while let Some(parent) = child.parent() {
        match parent.kind() {
            "arguments" => {
                let call = parent.parent()?;
                let callee = call
                    .child_by_field_name("function")
                    .or_else(|| call.child_by_field_name("constructor"))
                    .map_or("", |f| text(f, source));
                let last = callee.rsplit('.').next().unwrap_or(callee);
                if matches!(
                    last,
                    "startsWith"
                        | "includes"
                        | "createRouteMatcher"
                        | "Set"
                        | "has"
                        | "endsWith"
                        | "match"
                ) {
                    compared = true;
                } else if !matches!(last, "some" | "every" | "find") {
                    return None;
                }
            }
            "array" => compared = true,
            "binary_expression" => {
                let op = parent
                    .child_by_field_name("operator")
                    .map_or("", |o| text(o, source));
                match op {
                    "==" | "===" => compared = true,
                    "!=" | "!==" => {
                        compared = true;
                        negated = !negated;
                    }
                    _ => {}
                }
            }
            "unary_expression" if text(parent, source).starts_with('!') => negated = !negated,
            "pair" => {
                let key = parent
                    .child_by_field_name("key")
                    .map_or("", |k| text(k, source));
                if !compared {
                    return None;
                }
                return by_name(key);
            }
            "variable_declarator" => {
                if !compared {
                    return None;
                }
                let name = parent
                    .child_by_field_name("name")
                    .map_or("", |n| text(n, source));
                if name == "config" {
                    return None;
                }
                let says = by_name(name).unwrap_or_else(|| by_use(name, root, source, 0));
                return Some(if negated { flip(says) } else { says });
            }
            "if_statement" | "ternary_expression" => {
                let is_condition = parent
                    .child_by_field_name("condition")
                    .is_some_and(|c| c.id() == child.id());
                if !is_condition || !compared {
                    return None;
                }
                return Some(by_branch(parent, negated, source));
            }
            "return_statement" | "statement_block" => {
                return compared.then_some(if negated { Says::Open } else { Says::Unclear });
            }
            _ => {}
        }
        child = parent;
    }
    None
}

fn flip(s: Says) -> Says {
    match s {
        Says::Guarded => Says::Open,
        Says::Open => Says::Guarded,
        Says::Unclear => Says::Unclear,
    }
}

/// `if (path.startsWith('/dashboard') && !user) redirect(...)` guards; the same condition in
/// front of a plain "go on" opens.
fn by_branch(statement: Node<'_>, negated: bool, source: &str) -> Says {
    if negated {
        return Says::Open;
    }
    let branch = statement
        .child_by_field_name("consequence")
        .map_or("", |b| text(b, source));
    let stops = [
        "redirect",
        "401",
        "403",
        "protect",
        "return false",
        "throw",
        "rewrite",
    ]
    .iter()
    .any(|w| branch.contains(w));
    let goes_on = [
        ".next()",
        "return true",
        "return;",
        "return response",
        "return res",
    ]
    .iter()
    .any(|w| branch.contains(w));
    match (stops, goes_on) {
        (true, _) => Says::Guarded,
        (false, true) => Says::Open,
        _ => Says::Unclear,
    }
}

/// What a neutral name (`isDashboard`, `routes`) is used for in the conditions of the file.
fn by_use(name: &str, root: Node<'_>, source: &str, depth: usize) -> Says {
    if depth > 3 {
        return Says::Unclear;
    }
    for node in descendants(root) {
        if node.kind() != "identifier" || text(node, source) != name {
            continue;
        }
        let mut negated = false;
        let mut child = node;
        while let Some(parent) = child.parent() {
            match parent.kind() {
                "unary_expression" if text(parent, source).starts_with('!') => negated = !negated,
                "variable_declarator" => {
                    let target = parent.child_by_field_name("name");
                    if target.is_some_and(|t| t.id() == child.id()) {
                        break;
                    }
                    let next = target.map_or("", |n| text(n, source));
                    let says =
                        by_name(next).unwrap_or_else(|| by_use(next, root, source, depth + 1));
                    return if negated { flip(says) } else { says };
                }
                "if_statement" => {
                    let is_condition = parent
                        .child_by_field_name("condition")
                        .is_some_and(|c| c.id() == child.id());
                    if is_condition {
                        return by_branch(parent, negated, source);
                    }
                    break;
                }
                "statement_block" | "program" => break,
                _ => {}
            }
            child = parent;
        }
    }
    Says::Unclear
}

fn pair_value<'t>(node: Node<'t>, key: &str, source: &str) -> Option<Node<'t>> {
    descendants(node)
        .into_iter()
        .find(|n| {
            n.kind() == "pair"
                && n.child_by_field_name("key")
                    .is_some_and(|k| unquote(text(k, source)) == key)
        })?
        .child_by_field_name("value")
}

impl Pattern {
    /// Read one `matcher` text. `None` when it uses something this reader does not know.
    fn read(source: &str) -> Option<Self> {
        let chars: Vec<char> = source.chars().collect();
        let mut is = String::from("^");
        let mut not = Vec::new();
        let mut depth = 0usize;
        let mut i = 0;
        while i < chars.len() {
            let rest = &chars[i..];
            if rest.starts_with(&['(', '?', '!']) {
                let end = i + closing(rest)?;
                let body = without_lookahead(&chars[i + 3..end])?;
                let close = ")".repeat(depth);
                not.push(Regex::new(&format!("{is}(?:{body}){close}")).ok()?);
                i = end + 1;
                continue;
            }
            if depth == 0 && rest.starts_with(&['/', ':']) {
                let name = rest[2..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
                    .count();
                if name == 0 {
                    return None;
                }
                i += 2 + name;
                let mut inner = "[^/]+".to_string();
                if chars.get(i) == Some(&'(') {
                    let end = i + closing(&chars[i..])?;
                    inner = chars[i + 1..end].iter().collect();
                    if inner.contains("(?!") {
                        return None;
                    }
                    i = end + 1;
                }
                let part = match chars.get(i) {
                    Some('*') => format!("(?:/(?:{inner})(?:/.*)?|/)?"),
                    Some('+') => format!("/(?:{inner})(?:/.*)?"),
                    Some('?') => format!("(?:/(?:{inner}))?"),
                    _ => format!("/(?:{inner})"),
                };
                if matches!(chars.get(i), Some('*' | '+' | '?')) {
                    i += 1;
                }
                is.push_str(&part);
                continue;
            }
            let c = chars[i];
            match c {
                '(' => depth += 1,
                ')' => depth = depth.checked_sub(1)?,
                _ => {}
            }
            if depth == 0 && matches!(c, '.' | '$' | '^' | '[' | ']' | '{' | '}' | '|') {
                is.push('\\');
            }
            is.push(c);
            i += 1;
        }
        is.push_str("/?$");
        Some(Pattern {
            is: Regex::new(&is).ok()?,
            not,
        })
    }
}

/// The text of a "not this" group without the "not this" groups inside it. Clerk's own matcher
/// writes `js(?!on)` there, which only tells `x.js` from `x.json`: no address of an app has
/// either ending.
fn without_lookahead(chars: &[char]) -> Option<String> {
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i..].starts_with(&['(', '?', '!']) {
            i += closing(&chars[i..])? + 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    Some(out)
}

/// The position of the bracket that closes the one `chars` starts with.
fn closing(chars: &[char]) -> Option<usize> {
    let mut depth = 0usize;
    let mut skip = false;
    for (i, c) in chars.iter().enumerate() {
        if skip {
            skip = false;
            continue;
        }
        match c {
            '\\' => skip = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(pattern: &str, address: &str) -> bool {
        let p = Pattern::read(pattern).expect("the pattern is read");
        p.is.is_match(address) && !p.not.iter().any(|n| n.is_match(address))
    }

    #[test]
    fn a_matcher_is_read_as_next_js_reads_it() {
        for (pattern, yes, no) in [
            (
                "/dashboard/:path*",
                vec!["/dashboard", "/dashboard/a/b"],
                vec!["/dash", "/", "/dashboards"],
            ),
            (
                "/about/:path",
                vec!["/about/x"],
                vec!["/about", "/about/x/y"],
            ),
            (
                "/((?!api|_next/static|_next/image|favicon.ico).*)",
                vec!["/", "/invoices", "/a/b"],
                vec!["/api/invoices", "/_next/static/x"],
            ),
            (
                "/((?!_next|[^?]*\\.(?:html?|css|js(?!on)|png)).*)",
                vec!["/invoices", "/api/x"],
                vec!["/logo.png", "/_next/x"],
            ),
            (
                "/(api|trpc)(.*)",
                vec!["/api/x", "/trpc"],
                vec!["/invoices"],
            ),
            (
                "/((?!.*\\..*|_next).*)",
                vec!["/invoices"],
                vec!["/logo.png"],
            ),
            ("/", vec!["/"], vec!["/a"]),
            ("/admin", vec!["/admin", "/admin/"], vec!["/admin/users"]),
            ("/:path*", vec!["/", "/a", "/a/b"], vec![]),
        ] {
            for y in yes {
                assert!(runs(pattern, y), "{pattern} runs for {y}");
            }
            for n in no {
                assert!(!runs(pattern, n), "{pattern} does not run for {n}");
            }
        }
    }

    #[test]
    fn a_damaged_matcher_is_not_read_and_does_not_break_anything() {
        for p in ["/((?!api", "/)(", "/:", "/a(?!b(?!c)", "/:x(", "((((((((("] {
            assert!(Pattern::read(p).is_none(), "{p}");
        }
    }

    #[test]
    fn the_sign_in_flow_is_told_from_the_rest() {
        for a in [
            "/login",
            "/api/auth/callback/x",
            "/auth",
            "/api/auth/[...nextauth]",
        ] {
            assert!(is_sign_in_address(a), "{a}");
        }
        for a in ["/api/auth/users", "/invoices", "/loginhistory"] {
            assert!(!is_sign_in_address(a), "{a}");
        }
    }
}
