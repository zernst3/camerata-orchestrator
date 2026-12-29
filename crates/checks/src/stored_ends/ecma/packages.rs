//! The functions of packages that keep a value under a key.

use super::keys::Done;
use super::Finder;
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Value};
use crate::stored_ends::form::{Act, Hides, Store};
use crate::stored_ends::packages::{is_cookie_class, keeper_of, reason, KeyAt};

/// What gives every cookie at once, by key.
const ALL_COOKIES: &[(&str, &str)] = &[
    ("nookies", "parseCookies"),
    ("cookies-next", "getCookies"),
    ("cookie", "parse"),
    ("cookie", "parseCookie"),
    ("hono/cookie", "getCookie"),
];

impl Finder<'_, '_, '_> {
    /// The module and the name of the function of a package that a call calls.
    fn outside(&self, call: NodeId) -> Option<(&str, &str)> {
        let tree = &self.module.tree;
        // `persist<Cart>()(make, options)` calls what the first call gives.
        let mut callee = self.module.bare(tree.child(call, "function")?);
        if tree.is(callee, "call_expression") {
            callee = self.module.bare(tree.child(callee, "function")?);
        }
        match self.program.value(self.here(callee)) {
            Value::Outside(outside) => {
                let name = outside
                    .path
                    .last()
                    .copied()
                    .unwrap_or(match outside.is_main() {
                        true => tree.text(callee),
                        false => "",
                    });
                Some((outside.specifier, name))
            }
            _ => None,
        }
    }

    /// `useLocalStorage("theme", "light")` and its kind.
    pub(super) fn keeper(&mut self, call: NodeId) {
        let Some((package, function)) = self.outside(call) else {
            return;
        };
        let Some(keeper) = keeper_of(package, function) else {
            return;
        };
        let arguments = self.module.arguments(call);
        let key = match keeper.key {
            KeyAt::Argument(index) => arguments.get(index).copied(),
            KeyAt::Option(index, name) => {
                let options = arguments.get(index).map(|node| self.here(*node));
                let given = options.map(|at| setting(self.program, at, name));
                match given {
                    Some(Slot::Code(at)) if at.file == self.file => Some(at.node),
                    Some(_) => {
                        self.not_counted(
                            call,
                            reason(package_name(package)),
                            Hides::Store(keeper.store),
                        );
                        return;
                    }
                    // `persist<Cart>()`, the first of two calls.
                    None => return,
                }
            }
        };
        let Some(key) = key else {
            return;
        };
        let store = match keeper.store {
            Store::Local if self.names_a_session(&arguments) => Store::Session,
            store => store,
        };
        for act in keeper.acts {
            let done = Done {
                store,
                act: *act,
                at: call,
                // The package reads back what it writes.
                value: Some(call),
            };
            self.used(done, key);
        }
    }

    /// Whether one of the arguments after the key says that the value is kept for one visit.
    fn names_a_session(&self, arguments: &[NodeId]) -> bool {
        arguments.iter().skip(1).any(|node| {
            let value = match self.program.value(self.here(*node)) {
                Value::Code(code) => code,
                _ => self.here(*node),
            };
            let tree = self.program.module(value.file).map(|m| &m.tree);
            tree.is_some_and(|tree| {
                let mut names = tree.subtree(value.node);
                names.any(|n| {
                    matches!(tree.kind(n), "identifier" | "property_identifier")
                        && tree.text(n) == "sessionStorage"
                })
            })
        })
    }

    /// Whether a store, or the function that gives it, goes to the package that keeps the key.
    pub(super) fn is_for_a_keeper(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let arguments = tree.parent(node);
        if !tree.is(arguments, "arguments") {
            return false;
        }
        let call = tree.parent(arguments);
        self.outside(call).is_some_and(|(package, function)| {
            function == "createJSONStorage" || keeper_of(package, function).is_some()
        })
    }

    /// Whether an expression gives every cookie by its key: `parseCookies(ctx)`.
    pub(super) fn is_all_cookies(&self, at: At) -> bool {
        at.file == self.file
            && self.module.tree.is(at.node, "call_expression")
            && self.outside(at.node).is_some_and(|(package, function)| {
                let is_one = ALL_COOKIES.contains(&(package, function));
                // `getCookie(c)` gives all, `getCookie(c, "theme")` one.
                is_one && (package != "hono/cookie" || self.module.arguments(at.node).len() == 1)
            })
    }

    /// `new Cookies()` of `universal-cookie`.
    pub(super) fn is_cookie_object(&self, at: At) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let class = tree.child(at.node, "constructor");
        tree.is(at.node, "new_expression")
            && class.is_some_and(|node| {
                matches!(self.program.value(At { node, ..at }), Value::Outside(outside)
                    if is_cookie_class(outside.specifier))
            })
    }

    /// `const [cookies, setCookie, removeCookie] = useCookies(["theme"])` of `react-cookie`.
    pub(super) fn setters(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let (Some(pattern), Some(value)) = (tree.child(node, "name"), tree.child(node, "value"))
        else {
            return;
        };
        let value = self.module.bare(value);
        if !tree.is(pattern, "array_pattern")
            || !tree.is(value, "call_expression")
            || self.outside(value) != Some(("react-cookie", "useCookies"))
        {
            return;
        }
        // An empty place counts: `[, setCookie]`.
        let text = tree.text(pattern).trim_matches(['[', ']']);
        let names: Vec<&str> = text.split(',').map(str::trim).collect();
        let parts: Vec<NodeId> = tree.children(pattern).collect();
        for (index, name) in names.iter().enumerate() {
            let Some(part) = parts.iter().find(|p| tree.text(**p) == *name) else {
                continue;
            };
            let (uses, _) = self.module.uses_of(name, *part, super::MAX_KEYS);
            for one in uses {
                self.with_react_cookie(index, one);
            }
        }
    }

    /// One use of what `useCookies` gives at `index`.
    fn with_react_cookie(&mut self, index: usize, node: NodeId) {
        let tree = &self.module.tree;
        let up = tree.parent(node);
        let done = |act| Done {
            store: Store::Cookie,
            act,
            at: up,
            value: Some(up),
        };
        if index == 0 {
            if tree.child(up, "object") != Some(node) {
                return;
            }
            if let Some(key) = tree.child(up, "index") {
                self.used(done(Act::Read), key);
            } else if let Some(key) = tree.child(up, "property") {
                let name = plain_key(tree.text(key)).to_string();
                self.plain(done(Act::Read), name, key);
            }
            return;
        }
        let act = if index == 1 { Act::Write } else { Act::Remove };
        let is_called = tree.is(up, "call_expression") && tree.child(up, "function") == Some(node);
        if let Some(key) = self.module.arguments(up).first().filter(|_| is_called) {
            self.used(done(act), *key);
        }
    }

    /// `<ThemeProvider storageKey="ui-theme">` of `next-themes` keeps the theme.
    pub(super) fn themes(&mut self, element: NodeId) {
        let tree = &self.module.tree;
        let Some(name) = tree.child(element, "name") else {
            return;
        };
        let is_theme = matches!(self.program.value(self.here(name)), Value::Outside(outside)
            if outside.specifier == "next-themes" && outside.path == ["ThemeProvider"]);
        if !is_theme {
            return;
        }
        let given = tree.children(element).find(|attribute| {
            tree.is(*attribute, "jsx_attribute")
                && tree
                    .children(*attribute)
                    .next()
                    .is_some_and(|n| tree.text(n) == "storageKey")
        });
        let value = given.and_then(|attribute| tree.children(attribute).nth(1));
        let value = value.map(|value| match tree.is(value, "jsx_expression") {
            true => tree.children(value).next().unwrap_or(value),
            false => value,
        });
        for act in [Act::Write, Act::Read] {
            let done = Done {
                store: Store::Local,
                act,
                at: element,
                value: Some(element),
            };
            match value {
                Some(value) => self.used(done, value),
                None => self.plain(done, "theme".to_string(), element),
            }
        }
    }
}

fn package_name(path: &str) -> &str {
    path.split('/').next().unwrap_or(path)
}
