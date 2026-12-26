//! Cookies and browser storage in JavaScript and TypeScript.
//!
//! Read on 2026-12-24 in the packages: `js-cookie` 3.0.8, `next` 16.5.3 and `express` 5.3.0. The
//! browser's own: <https://developer.mozilla.org/en-US/docs/Web/API/Web_Storage_API> and
//! <https://developer.mozilla.org/en-US/docs/Web/API/Document/cookie>.

use std::cell::OnceCell;
use std::collections::HashMap;

use super::form::{Act, NotCounted, Store, StoredEnds, StoredUse};
use super::packages::{not_read, reason};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{ParamRef, Piece, Reader, Text};
use crate::client_server::Place;
use crate::model_calls::skipped;

/// Functions that hand a key on to one another.
const MAX_CALLERS: usize = 4;
/// The keys one place may use.
const MAX_KEYS: usize = 40;

/// The members of a store that are no keys.
const OF_STORE: &[&str] = &["getItem", "setItem", "removeItem", "clear", "key", "length"];

pub(super) fn read(files: &[(String, String)]) -> StoredEnds {
    let (program, unread) = Program::read(files, |path| !skipped(path));
    let mut ends = StoredEnds::default();
    for (file, module) in program.files() {
        let mut finder = Finder {
            program: &program,
            callers: OnceCell::new(),
            module,
            file,
            ends: &mut ends,
        };
        for node in module.tree.subtree(module.tree.root()) {
            finder.node(node);
        }
    }
    ends.not_counted
        .extend(unread.into_iter().map(|(file, reason)| NotCounted {
            place: Place::top(&file),
            reason: reason.to_string(),
        }));
    ends
}

struct Finder<'a, 'p, 's> {
    program: &'p Program<'s>,
    callers: OnceCell<HashMap<At, Vec<At>>>,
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

    fn not_counted(&mut self, node: NodeId, reason: String) {
        self.ends.not_counted.push(NotCounted {
            place: Place::of(self.program, self.here(node)),
            reason,
        });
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
            }
            "member_expression" | "subscript_expression" => self.member(node),
            "assignment_expression" => self.page_cookie(node),
            "variable_declarator" => self.taken_apart(node),
            _ => {}
        }
        if matches!(tree.kind(node), "identifier" | "member_expression") {
            self.whole(node);
        }
    }

    fn package(&mut self, node: NodeId, specifier: Option<&str>) {
        if let Some(package) = specifier.and_then(not_read) {
            self.not_counted(node, reason(package));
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
        if let Some(store) = self.store(object) {
            if let (Some(act), Some(key)) = (act_of(method), first) {
                self.used(store, act, key);
            }
            return;
        }
        if let Some(param) = self.param(object).filter(|_| act_of(method).is_some()) {
            return self.call_on_a_param(&param, method, first);
        }
        if self.is_cookies(object) {
            let act = match method {
                "get" | "has" => Act::Read,
                "set" => Act::Write,
                "delete" | "remove" => Act::Remove,
                "getAll" | "toString" => {
                    return self.not_counted(call, "all cookies are read at once".to_string());
                }
                _ => return,
            };
            match first.map(|key| self.name_in(key)) {
                Some(key) => self.used(Store::Cookie, act, key),
                None if act == Act::Read => {
                    self.not_counted(call, "all cookies are read at once".to_string());
                }
                None => {}
            }
            return;
        }
        match (method, first, arguments.get(1)) {
            // `res.cookie(name, value)` of Express.
            ("cookie", Some(key), Some(_)) => self.used(Store::Cookie, Act::Write, key),
            ("clearCookie", Some(key), _) => self.used(Store::Cookie, Act::Remove, key),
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

    /// `store.getItem(key)` in a function that gets the store: each caller gives a store and its
    /// key together.
    fn call_on_a_param(&mut self, param: &ParamRef<'s>, method: &str, key: Option<NodeId>) {
        let (Some(act), Some(key)) = (act_of(method), key) else {
            return;
        };
        let program = self.program;
        let texts = Reader::new(program).read(self.here(key));
        let calls = self.callers().get(&param.function).cloned();
        for call in calls.unwrap_or_default() {
            let given = arguments(program, call);
            let store = given.get(param.index).and_then(|at| store(program, *at));
            if let Some(store) = store {
                let filled = Reader::new(program).filled(&texts, param.function, &given);
                self.used_as(store, act, self.followed(filled), key);
            }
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
            Value::Code(code) if is_from_next(code) => true,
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
            tree.is(object, "member_expression") && self.is_cookies(object)
        };
        let store = match store {
            Some(store) => store,
            None if is_cookies() => Store::Cookie,
            None => return,
        };
        let act = match tree.kind(up) {
            "assignment_expression" if tree.field(node) == "left" => Act::Write,
            "unary_expression" if tree.text(up).starts_with("delete") => Act::Remove,
            _ => Act::Read,
        };
        if let Some(index) = tree.child(node, "index") {
            return self.used(store, act, index);
        }
        let Some(property) = tree.child(node, "property") else {
            return;
        };
        let key = tree.text(property);
        let is_method = tree.is(up, "call_expression") && tree.field(node) == "function";
        if !is_method && !OF_STORE.contains(&key) {
            self.add(store, act, key.to_string(), node);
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
            || !tree.is(value, "member_expression")
            || !self.is_cookies(value)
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
                self.not_counted(part, "all cookies are read at once".to_string());
            } else {
                let key = plain_key(tree.text(key)).to_string();
                self.add(Store::Cookie, Act::Read, key, part);
            }
        }
    }

    /// `document.cookie = "theme=dark; path=/"`.
    fn page_cookie(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let (Some(left), Some(right)) = (tree.child(node, "left"), tree.child(node, "right"))
        else {
            return;
        };
        if self.is_page_cookie(left) {
            self.cookie_text(right);
        }
    }

    fn is_page_cookie(&self, node: NodeId) -> bool {
        matches!(self.program.value(self.here(node)), Value::Global(path)
            if own(&path) == ["document", "cookie"])
    }

    /// The text of a `Set-Cookie`: the key stands before the first `=`.
    fn cookie_text(&mut self, node: NodeId) {
        for text in self.texts(node) {
            let written = shown(&text);
            let lower = written.to_ascii_lowercase();
            let is_removed = ["max-age=0", "max-age=-", "01 jan 1970"]
                .iter()
                .any(|sign| lower.contains(sign));
            let act = if is_removed { Act::Remove } else { Act::Write };
            let key = written.split_once('=').map_or("{}", |(key, _)| key);
            self.add(Store::Cookie, act, key.trim().to_string(), node);
        }
    }

    /// A store or the page's cookies that go on as a whole.
    fn whole(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let up = tree.parent(node);
        let field = tree.field(node);
        if tree.is(node, "member_expression") && self.is_page_cookie(node) {
            if !(field == "left" && tree.is(up, "assignment_expression")) {
                self.not_counted(node, "`document.cookie` is read as a whole".to_string());
            }
            return;
        }
        let Some(store) = self.store(node) else {
            return;
        };
        let goes_on = match tree.kind(up) {
            "arguments" => !self.is_followed(node),
            "return_statement"
            | "pair"
            | "array"
            | "spread_element"
            | "shorthand_property_identifier" => true,
            "arrow_function" => field == "body",
            "for_in_statement" => field == "right",
            "assignment_expression" => field == "right",
            _ => false,
        };
        if goes_on {
            let reason = format!("{} goes to code that is not read", name_of(store));
            self.not_counted(node, reason);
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

    fn used(&mut self, store: Store, act: Act, key: NodeId) {
        self.used_as(store, act, self.texts(key), key);
    }

    fn used_as(&mut self, store: Store, act: Act, texts: Vec<Text<'s>>, key: NodeId) {
        let mut found: Vec<String> = Vec::new();
        for text in texts {
            let key = shown(&text);
            if !found.contains(&key) {
                found.push(key);
            }
        }
        for one in found {
            self.add(store, act, one, key);
        }
    }

    fn add(&mut self, store: Store, act: Act, key: String, node: NodeId) {
        if key.replace("{}", "").is_empty() {
            let name = name_of(store);
            self.not_counted(node, format!("a key of {name} that the code does not show"));
            return;
        }
        self.ends.uses.push(StoredUse {
            store,
            act,
            key,
            place: Place::of(self.program, self.here(node)),
        });
    }

    /// The texts an expression may be, with what the callers give for the parameters in it.
    fn texts(&self, node: NodeId) -> Vec<Text<'s>> {
        self.followed(Reader::new(self.program).read(self.here(node)))
    }

    fn followed(&self, mut texts: Vec<Text<'s>>) -> Vec<Text<'s>> {
        for _ in 0..MAX_CALLERS {
            let mut is_done = true;
            let mut next = Vec::new();
            for text in texts {
                let function = text.iter().find_map(|piece| match piece {
                    Piece::Param(param) => Some(param.function),
                    _ => None,
                });
                let calls = function.and_then(|f| self.callers().get(&f));
                let (Some(function), Some(calls)) = (function, calls) else {
                    next.push(text);
                    continue;
                };
                is_done = false;
                for call in calls {
                    let given = arguments(self.program, *call);
                    let reader = Reader::new(self.program);
                    next.extend(reader.filled(std::slice::from_ref(&text), function, &given));
                }
            }
            texts = next;
            if is_done || texts.len() > MAX_KEYS {
                break;
            }
        }
        // `undefined` is no key.
        texts.retain(|text| text.as_slice() != [Piece::Nothing]);
        texts
    }

    fn callers(&self) -> &HashMap<At, Vec<At>> {
        self.callers.get_or_init(|| {
            let mut callers: HashMap<At, Vec<At>> = HashMap::new();
            for (file, module) in self.program.files() {
                for node in &module.calls {
                    let call = At { file, node: *node };
                    if let Some(function) = self.program.callee(call) {
                        callers.entry(function).or_default().push(call);
                    }
                }
            }
            callers
        })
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
