//! Cookies and browser storage in JavaScript and TypeScript.
//!
//! Read on 2026-12-24 in the packages: `js-cookie` 3.0.8, `next` 16.5.3 and `express` 5.3.0. The
//! browser's own: <https://developer.mozilla.org/en-US/docs/Web/API/Web_Storage_API> and
//! <https://developer.mozilla.org/en-US/docs/Web/API/Document/cookie>.

mod aliases;
mod held;
mod inside;
mod keys;
mod looked_at;
mod names;
mod packages;
mod page;
mod scripts;
mod versions;
mod written;

use self::keys::Done;
pub(super) use self::scripts::beside_code;
use super::form::{Act, Hides, NotCounted, Store, StoredEnds};
use super::packages::{not_read, reason};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{ParamRef, Piece, Text};
use crate::client_server::Place;
use crate::ends_shared::CallsByFunction;
use crate::model_calls::skipped;

/// Functions that hand a key on to one another.
const MAX_CALLERS: usize = 4;
/// The keys one place may use.
const MAX_KEYS: usize = 40;

/// The members of a store that are no keys.
const OF_STORE: &[&str] = &["getItem", "setItem", "removeItem", "clear", "key", "length"];

pub(super) fn read(files: &[(String, String)]) -> StoredEnds {
    let pages = scripts::of_pages(files);
    let settings = aliases::of_folders(files);
    if pages.is_empty() && settings.is_empty() {
        return read_code(files);
    }
    // The program holds one list of files, and only such an app pays for the copy.
    let is_replaced = |path: &str| {
        let folder = &path[..path.rfind('/').map_or(0, |at| at + 1)];
        let is_config = path[folder.len()..].contains("sconfig");
        is_config
            && settings
                .iter()
                .any(|(own, _)| own.strip_prefix(folder) == Some("jsconfig.json"))
    };
    let code = files
        .iter()
        .filter(|(path, _)| scripts::is_for_code(path) && !is_replaced(path));
    let all: Vec<(String, String)> = code.cloned().chain(pages).chain(settings.clone()).collect();
    let mut ends = read_code(&all);
    scripts::name_pages(&mut ends);
    ends
}

fn read_code(files: &[(String, String)]) -> StoredEnds {
    let (program, unread) = Program::read(files, |path| !skipped(path));
    let mut ends = StoredEnds::default();
    let callers = CallsByFunction::default();
    let held = held::Names::default();
    for (file, module) in program.files() {
        let mut finder = Finder {
            program: &program,
            callers: &callers,
            names: &held,
            module,
            file,
            ends: &mut ends,
        };
        for node in module.tree.subtree(module.tree.root()) {
            finder.node(node);
        }
    }
    names::find(&program, &mut ends);
    let is_whole = |file: &str| {
        let module = program.file_at(file).and_then(|file| program.module(file));
        module.is_some_and(|module| !module.tree.lacks_code())
    };
    let unread = unread.into_iter().filter(|(file, _)| !is_whole(file));
    ends.not_counted
        .extend(unread.map(|(file, reason)| NotCounted {
            place: Place::top(&file),
            reason: reason.to_string(),
            hides: Hides::File,
        }));
    ends
}

struct Finder<'a, 'p, 's> {
    program: &'p Program<'s>,
    callers: &'a CallsByFunction,
    names: &'a held::Names,
    module: &'p Module<'s>,
    file: FileId,
    ends: &'a mut StoredEnds,
}

impl<'s> Finder<'_, '_, 's> {
    fn here(&self, node: NodeId) -> At {
        At {
            file: self.file,
            node,
        }
    }

    fn not_counted(&mut self, node: NodeId, reason: String, hides: Hides) {
        self.ends.not_counted.push(NotCounted {
            place: Place::of(self.program, self.here(node)),
            reason,
            hides,
        });
    }

    /// All cookies go on at once: any of them may be read there.
    fn all_cookies(&mut self, node: NodeId) {
        let reason = "all cookies are read at once".to_string();
        self.not_counted(node, reason, Hides::Store(Store::Cookie));
    }

    fn node(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        match tree.kind(node) {
            "import_statement" => {
                let source = tree.child(node, "source").map(|s| plain_key(tree.text(s)));
                self.package(node, source);
            }
            "call_expression" => {
                let required = self.module.required(node);
                self.package(node, required);
                self.call(node);
                self.keeper(node);
            }
            "member_expression" | "subscript_expression" => self.member(node),
            "assignment_expression" => self.page_cookie(node),
            "variable_declarator" => {
                self.taken_apart(node);
                self.setters(node);
            }
            "jsx_opening_element" | "jsx_self_closing_element" => self.themes(node),
            _ => {}
        }
        if matches!(tree.kind(node), "identifier" | "member_expression") {
            self.whole(node);
        }
    }

    fn package(&mut self, node: NodeId, specifier: Option<&str>) {
        if let Some((package, hides)) = specifier.and_then(not_read) {
            self.not_counted(node, reason(package), hides);
        }
    }

    /// The store of the browser that an expression is.
    fn store(&self, node: NodeId) -> Option<Store> {
        store(self.program, self.here(node))
    }

    fn call(&mut self, call: NodeId) {
        let tree = &self.module.tree;
        let Some(callee) = tree.child(call, "function").map(|c| self.module.bare(c)) else {
            return;
        };
        if !tree.is(callee, "member_expression") {
            return;
        }
        let (Some(object), Some(method)) = (
            tree.child(callee, "object"),
            tree.child(callee, "property").map(|p| tree.text(p)),
        ) else {
            return;
        };
        let arguments = self.module.arguments(call);
        let first = arguments.first().copied();
        let done = |store, act| Done {
            store,
            act,
            at: call,
            value: arguments.get(1).copied().filter(|_| act == Act::Write),
        };
        if let Some(store) = self.store(object) {
            if let (Some(act), Some(key)) = (act_of(method), first) {
                self.used(done(store, act), key);
            }
            return;
        }
        if let (Some(act), Some(key)) = (act_of(method), first) {
            if let Some(param) = self.param(object) {
                // The caller says which store it is.
                return self.on_a_param(&param, done(Store::Local, act), key);
            }
        }
        if self.is_cookies(object) {
            let act = match method {
                "get" | "has" => Act::Read,
                "set" => Act::Write,
                "delete" | "remove" => Act::Remove,
                "getAll" | "toString" => return self.all_cookies(call),
                _ => return,
            };
            match first.map(|key| self.name_in(key)) {
                Some(key) => self.used(done(Store::Cookie, act), key),
                None if act == Act::Read => self.all_cookies(call),
                None => {}
            }
            return;
        }
        match (method, first, arguments.get(1)) {
            // `res.cookie(name, value)` of Express.
            ("cookie", Some(key), Some(_)) => self.used(done(Store::Cookie, Act::Write), key),
            ("clearCookie", Some(key), _) => self.used(done(Store::Cookie, Act::Remove), key),
            ("setHeader" | "append" | "header" | "set", Some(header), Some(value)) => {
                let name = plain_key(tree.text(header));
                if tree.is(header, "string") && name.eq_ignore_ascii_case("set-cookie") {
                    let value = self.module.bare(*value);
                    if tree.is(value, "array") {
                        let each: Vec<NodeId> = tree.children(value).collect();
                        each.into_iter().for_each(|one| self.cookie_text(one));
                    } else {
                        self.cookie_text(value);
                    }
                }
            }
            _ => {}
        }
    }

    /// The parameter that an expression is.
    fn param(&self, node: NodeId) -> Option<ParamRef<'s>> {
        match self.program.value(self.here(node)) {
            Value::Param(file, param) if param.path.is_empty() => Some(ParamRef::new(file, &param)),
            _ => None,
        }
    }

    /// Whether the store at `node` goes to a function of the repository that only gets, sets and
    /// removes keys on it.
    fn is_followed(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let call = self.here(tree.parent(tree.parent(node)));
        let given = arguments(self.program, call);
        let index = given.iter().position(|at| at.node == node);
        let (Some(function), Some(index)) = (self.program.callee(call), index) else {
            return false;
        };
        let Some(module) = self.program.module(function.file) else {
            return false;
        };
        let inside = &module.tree;
        let Some(body) = inside.child(function.node, "body") else {
            return false;
        };
        let mut uses = inside
            .subtree(body)
            .filter(|n| {
                matches!(
                    inside.kind(*n),
                    "identifier" | "shorthand_property_identifier"
                )
            })
            .filter(|n| {
                matches!(self.program.value(At { node: *n, ..function }), Value::Param(file, p)
                    if file == function.file && p.function == function.node && p.index == index)
            })
            .peekable();
        uses.peek().is_some()
            && uses.all(|n| {
                let member = inside.parent(n);
                let method = inside.child(member, "property").map(|p| inside.text(p));
                inside.field(n) == "object"
                    && inside.field(member) == "function"
                    && method.and_then(act_of).is_some()
            })
    }

    /// Whether an expression is the cookies of a request, a response or the page.
    fn is_cookies(&self, object: NodeId) -> bool {
        let tree = &self.module.tree;
        let object = self.module.bare(object);
        let is_from_next = |at: At| {
            let Some(module) = self.program.module(at.file) else {
                return false;
            };
            let call = module.bare(at.node);
            let callee = module.tree.child(call, "function");
            module.tree.is(call, "call_expression")
                && callee.is_some_and(|node| {
                    matches!(self.program.value(At { node, ..at }), Value::Outside(outside)
                        if outside.specifier == "next/headers" && outside.path == ["cookies"])
                })
        };
        match self.program.value(self.here(object)) {
            Value::Outside(outside) => outside.specifier == "js-cookie" && outside.is_main(),
            Value::Global(path) => {
                own(&path) == ["cookieStore"]
                    || (path.len() > 1 && path.last().is_some_and(|last| *last == "cookies"))
            }
            Value::Code(code) if is_from_next(code) || self.is_cookie_object(code) => true,
            Value::Param(_, param) if param.path.last().is_some_and(|key| *key == "cookies") => {
                true
            }
            _ => {
                tree.is(object, "member_expression")
                    && tree
                        .child(object, "property")
                        .is_some_and(|key| matches!(tree.text(key), "cookies" | "signedCookies"))
            }
        }
    }

    /// Whether an expression is, or is a name for, `parseCookies(ctx)`.
    fn is_every_cookie(&self, node: NodeId) -> bool {
        matches!(self.program.value(self.here(node)), Value::Code(code) if self.is_all_cookies(code))
    }

    /// `localStorage.theme`, `localStorage["theme"]`, `req.cookies.theme`.
    fn member(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let up = tree.parent(node);
        let Some(object) = tree.child(node, "object") else {
            return;
        };
        let store = self.store(object);
        let is_cookies = || {
            let object = self.module.bare(object);
            // `const jar = await cookies()` has methods only.
            (tree.is(object, "member_expression") && self.is_cookies(object))
                || self.is_every_cookie(object)
        };
        let store = match store {
            Some(store) => store,
            None if is_cookies() => Store::Cookie,
            None => return,
        };
        let mut done = Done {
            store,
            act: Act::Read,
            at: node,
            value: None,
        };
        match tree.kind(up) {
            "assignment_expression" if tree.field(node) == "left" => {
                done.act = Act::Write;
                done.value = tree.child(up, "right");
            }
            "unary_expression" if tree.text(up).starts_with("delete") => done.act = Act::Remove,
            _ => {}
        }
        if let Some(index) = tree.child(node, "index") {
            return self.used(done, index);
        }
        let Some(property) = tree.child(node, "property") else {
            return;
        };
        let key = tree.text(property);
        let is_method = tree.is(up, "call_expression") && tree.field(node) == "function";
        if !is_method && !OF_STORE.contains(&key) {
            self.plain(done, key.to_string(), node);
        }
    }

    /// `const { theme } = req.cookies`.
    fn taken_apart(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let (Some(pattern), Some(value)) = (tree.child(node, "name"), tree.child(node, "value"))
        else {
            return;
        };
        let value = self.module.bare(value);
        if !tree.is(pattern, "object_pattern")
            || !(tree.is(value, "member_expression") && self.is_cookies(value)
                || self.is_every_cookie(value))
        {
            return;
        }
        let parts: Vec<NodeId> = tree.children(pattern).collect();
        for part in parts {
            let key = tree
                .child(part, "key")
                .or_else(|| tree.child(part, "left"))
                .unwrap_or(part);
            if tree.is(part, "rest_pattern") {
                self.all_cookies(part);
            } else {
                let key = plain_key(tree.text(key)).to_string();
                let done = Done {
                    store: Store::Cookie,
                    act: Act::Read,
                    // What becomes of the name is not looked at.
                    at: part,
                    value: Some(part),
                };
                self.plain(done, key, part);
            }
        }
    }

    /// A store or the page's cookies that go on as a whole.
    fn whole(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let up = tree.parent(node);
        let field = tree.field(node);
        if tree.is(node, "member_expression") && self.is_page_cookie(node) {
            if !(field == "left" && tree.is(up, "assignment_expression")) {
                self.page_cookies_read(node);
            }
            return;
        }
        let Some(store) = self.store(node) else {
            return;
        };
        let goes_on = match tree.kind(up) {
            "arguments" => !self.is_followed(node) && !self.is_for_a_keeper(node),
            "return_statement"
            | "pair"
            | "array"
            | "spread_element"
            | "shorthand_property_identifier" => true,
            "arrow_function" => field == "body" && !self.is_for_a_keeper(up),
            "for_in_statement" => field == "right",
            "assignment_expression" => field == "right",
            _ => false,
        };
        if goes_on {
            let reason = format!("{} goes to code that is not read", name_of(store));
            self.not_counted(node, reason, Hides::Store(store));
        }
    }

    /// `set({ name: "theme", value })` gives the name inside an object.
    fn name_in(&self, node: NodeId) -> NodeId {
        let tree = &self.module.tree;
        let node = self.module.bare(node);
        if !tree.is(node, "object") {
            return node;
        }
        let mut pairs = tree.children(node).filter(|n| tree.is(*n, "pair"));
        let name = pairs.find(|pair| {
            let key = tree.child(*pair, "key");
            key.is_some_and(|key| plain_key(tree.text(key)) == "name")
        });
        name.and_then(|pair| tree.child(pair, "value"))
            .unwrap_or(node)
    }
}

fn act_of(method: &str) -> Option<Act> {
    match method {
        "getItem" => Some(Act::Read),
        "setItem" => Some(Act::Write),
        "removeItem" => Some(Act::Remove),
        _ => None,
    }
}

/// The store of the browser that an expression is.
fn store(program: &Program<'_>, at: At) -> Option<Store> {
    let Value::Global(path) = program.value(at) else {
        return None;
    };
    match own(&path) {
        ["localStorage"] => Some(Store::Local),
        ["sessionStorage"] => Some(Store::Session),
        _ => None,
    }
}

/// What a call gives, in order.
fn arguments(program: &Program<'_>, call: At) -> Vec<At> {
    let module = program.module(call.file);
    let given = module.map_or_else(Vec::new, |module| module.arguments(call.node));
    given.into_iter().map(|node| At { node, ..call }).collect()
}

/// A name of the page without `window` before it.
fn own<'a, 's>(path: &'a [&'s str]) -> &'a [&'s str] {
    match path {
        ["window" | "globalThis" | "self", rest @ ..] if !rest.is_empty() => rest,
        path => path,
    }
}

/// A text with `{}` for each part the code does not show.
fn shown(text: &Text<'_>) -> String {
    let mut found = String::new();
    for piece in text {
        match piece {
            Piece::Text(text) => found.push_str(text),
            Piece::Nothing => {}
            _ if found.ends_with("{}") => {}
            _ => found.push_str("{}"),
        }
    }
    found
}

fn name_of(store: Store) -> &'static str {
    match store {
        Store::Cookie => "a cookie",
        Store::Local => "local storage",
        Store::Session => "session storage",
    }
}
