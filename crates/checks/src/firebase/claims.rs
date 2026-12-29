//! Whether a function gives rights to a person whom the request names:
//! `setCustomUserClaims(request.data.uid, { admin: true })`.
//!
//! A custom claim is a right, so the call is a write like `.update(` on a record that the caller
//! chooses. Not every such call is meant: a function may give the caller a claim of their own, or
//! give one to a new account. So the id is followed from the request to the call, through names,
//! patterns, a loop, a lookup of the user (`getUserByEmail`) and helpers in the same file. What this
//! reader does not know leads to no finding, as everywhere in [`super::functions`].
//!
//! It is silent when an earlier call asks whether the caller is an admin. That is told by the name of
//! the call (`requireAdmin(request)`), and only when it gets the request itself, stands under no
//! condition of its own and has no body in this file: the body of one in the file says for itself
//! whether it looks at the caller. A name for one from another file (`require("./requireAdmin")`) is no
//! body.

use std::collections::{BTreeSet, HashMap, HashSet};

use tree_sitter::Node;

use super::functions::{is_function_node, text, HandlerKind};

const SETS_CLAIMS: &str = "setCustomUserClaims";

/// Where a request holds what the caller sends: a callable function in `data`, an HTTP one in the rest.
const INPUT: &[&str] = &["data", "body", "query", "params"];

/// Calls that give back the person, or the value, that they were given.
const PASSES_ON: &[&str] = &[
    "getUser",
    "getUserByEmail",
    "getUserByPhoneNumber",
    "getUserByProviderUid",
    "String",
    "parse",
    "parseAsync",
    // A schema that says whether the input fits: Zod, then Joi and Yup.
    "safeParse",
    "safeParseAsync",
    "validate",
    "validateAsync",
    "validateSync",
    "trim",
    "toString",
    "toLowerCase",
    "filter",
    "map",
    "then",
    "catch",
];

/// Calls that hand each value of the object, or its result, to the function they are given.
const HANDS_ON: &[&str] = &["map", "forEach", "flatMap", "then"];

/// How deep an expression, or a chain of helpers, is followed.
const MAX_DEPTH: usize = 40;
const MAX_HELPERS: usize = 4;

type Declarations<'t> = HashMap<String, Node<'t>>;

/// What the names of one function hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Names {
    /// The request itself.
    request: BTreeSet<String>,
    /// Something that the caller sent, or the person it names.
    sent: BTreeSet<String>,
}

struct Reader<'a, 't> {
    source: &'a str,
    decls: &'a Declarations<'t>,
}

/// Whether the handler `function` gives rights to a person whom its request names, and asks nobody
/// before.
pub(super) fn handler_gives_rights<'t>(
    kind: HandlerKind,
    function: Node<'t>,
    wrapper: Option<&str>,
    decls: &Declarations<'t>,
    source: &str,
) -> bool {
    if !source.contains(SETS_CLAIMS) || wrapper.is_some_and(asks_for_an_admin) {
        return false;
    }
    let reader = Reader { source, decls };
    let params = parameters(function);
    let mut names = Names::default();
    if let Some(first) = params.first().copied() {
        match first.kind() {
            "identifier" => {
                let name = text(first, source);
                // `onCall((data, context) => ...)` of the first generation gets the input itself.
                let is_input = kind == HandlerKind::Call
                    && !matches!(name, "request" | "req")
                    && (params.len() > 1 || name == "data");
                let is_the = |all: &mut BTreeSet<String>| all.insert(name.to_string());
                match is_input {
                    true => is_the(&mut names.sent),
                    false => is_the(&mut names.request),
                };
            }
            _ if !reader.bind_request(first, &mut names) && params.len() > 1 => {
                reader.bind(first, &mut names.sent);
            }
            _ => {}
        }
    }
    if let (HandlerKind::Call, Some(context)) = (kind, params.get(1)) {
        reader.bind(*context, &mut names.request);
    }
    reader.gives_rights(function, names, 0)
}

/// The same for the routes of an app that stand in this file: `app.post("/staff", handler)`.
pub(super) fn routes_give_rights<'t>(
    root: Node<'t>,
    decls: &Declarations<'t>,
    source: &str,
) -> bool {
    const ROUTES: &[&str] = &["get", "post", "put", "patch", "delete", "all", "use"];
    if !source.contains(SETS_CLAIMS) {
        return false;
    }
    let reader = Reader { source, decls };
    let calls = nodes(root)
        .into_iter()
        .filter(|n| n.kind() == "call_expression");
    calls
        .filter(|call| {
            let name = reader.called(*call);
            name.is_some_and(|name| ROUTES.contains(&name)) && reader.object_of(*call).is_some()
        })
        .any(|call| {
            let args = arguments(call);
            let is_guard = |arg: &Node<'_>| {
                let name = match arg.kind() {
                    "identifier" => Some(text(*arg, source)),
                    "call_expression" => reader.called(*arg),
                    _ => None,
                };
                name.is_some_and(asks_for_an_admin)
            };
            if args.iter().any(is_guard) {
                return false;
            }
            let functions = args.iter().filter_map(|arg| reader.function_of(*arg));
            functions
                .filter(|f| parameters(*f).len() > 1)
                .any(|f| handler_gives_rights(HandlerKind::Request, f, None, decls, source))
        })
}

/// Whether a call of this name asks for an admin: `requireAdmin`, `isAdmin`, `adminOnly`. One that may
/// make an admin (`setAdmin`, `ensureAdminClaim`) doesn't.
fn asks_for_an_admin(name: &str) -> bool {
    const ASKS: &[&str] = &["require", "assert", "ensure", "check", "verify", "must"];
    const WHOLE: &[&str] = &["adminonly", "onlyadmin", "onlyadmins", "withadmin"];
    let lower = name.to_ascii_lowercase();
    let is_question = |word: &str| {
        let rest = name.strip_prefix(word);
        rest.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase() || c == '_'))
    };
    if WHOLE.contains(&lower.as_str()) {
        return true;
    }
    lower.contains("admin")
        && !["claim", "sdk"].iter().any(|w| lower.contains(w))
        && (ASKS.iter().any(|w| lower.starts_with(w)) || is_question("is") || is_question("has"))
}

impl<'t> Reader<'_, 't> {
    /// Whether a call in `function`, or in a helper that it calls, sets the claims of a person that
    /// was sent.
    fn gives_rights(&self, function: Node<'t>, mut names: Names, helpers: usize) -> bool {
        let all = nodes(function);
        // A name can get its value before the one it is made of was read.
        loop {
            let before = names.clone();
            for node in &all {
                self.learn(*node, &mut names);
            }
            if names == before {
                break;
            }
        }
        let calls = all.iter().filter(|n| n.kind() == "call_expression");
        let calls: Vec<Node<'t>> = calls.copied().collect();
        calls.iter().any(|call| {
            let args = arguments(*call);
            if self.called(*call) == Some(SETS_CLAIMS) {
                let person = args.first();
                return person.is_some_and(|p| self.was_sent(*p, &names, 0))
                    && !self.was_asked(*call, &calls, &names);
            }
            if helpers >= MAX_HELPERS {
                return false;
            }
            let callee = call.child_by_field_name("function");
            let callee = callee.filter(|c| c.kind() == "identifier");
            let helper = callee.and_then(|c| self.function_of(c));
            let Some(helper) = helper.filter(|h| h.id() != function.id()) else {
                return false;
            };
            let mut inside = Names::default();
            for (param, arg) in parameters(helper).into_iter().zip(args) {
                if self.is_request(arg, &names) {
                    if !self.bind_request(param, &mut inside) {
                        self.bind(param, &mut inside.request);
                    }
                } else if self.was_sent(arg, &names, 0) {
                    self.bind(param, &mut inside.sent);
                }
            }
            inside != Names::default()
                && self.gives_rights(helper, inside, helpers + 1)
                && !self.was_asked(*call, &calls, &names)
        })
    }

    /// Whether one of the `calls` before `call` asks if the caller is an admin.
    fn was_asked(&self, call: Node<'t>, calls: &[Node<'t>], names: &Names) -> bool {
        calls.iter().any(|check| {
            let name = self.called(*check).unwrap_or_default();
            // The next block around the check holds the call too, so there is no way past it.
            let block = around(*check, "statement_block");
            check.end_byte() <= call.start_byte()
                && asks_for_an_admin(name)
                && !self.decls.get(name).is_some_and(|d| is_function_node(*d))
                && arguments(*check).iter().any(|a| self.is_request(*a, names))
                && block.is_none_or(|b| b.end_byte() >= call.end_byte())
        })
    }

    /// Add what `node` gives to names.
    fn learn(&self, node: Node<'t>, names: &mut Names) {
        let field = |name: &str| node.child_by_field_name(name);
        let (to, from) = match node.kind() {
            "variable_declarator" => (field("name"), field("value")),
            "assignment_expression" | "for_in_statement" => (field("left"), field("right")),
            "call_expression" => {
                let hands_on = self.called(node).is_some_and(|n| HANDS_ON.contains(&n));
                let to = arguments(node).first().and_then(|f| self.function_of(*f));
                let to = to.filter(|_| hands_on).map(parameters);
                (to.and_then(|p| p.first().copied()), self.object_of(node))
            }
            _ => return,
        };
        let (Some(to), Some(from)) = (to, from) else {
            return;
        };
        if self.is_request(from, names) {
            if to.kind() == "identifier" {
                self.bind(to, &mut names.request);
            } else {
                self.bind_request(to, names);
            }
        } else if self.was_sent(from, names, 0) {
            self.bind(to, &mut names.sent);
        }
    }

    /// Whether `node` is the request itself.
    fn is_request(&self, node: Node<'t>, names: &Names) -> bool {
        node.kind() == "identifier" && names.request.contains(text(node, self.source))
    }

    /// Whether the value of `node` is something that the caller sent, or the person it names.
    fn was_sent(&self, node: Node<'t>, names: &Names, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let was = |n: Node<'t>| self.was_sent(n, names, depth + 1);
        let field = |name: &str| node.child_by_field_name(name);
        let mut cursor = node.walk();
        let mut inner = node.named_children(&mut cursor);
        match node.kind() {
            "identifier" | "shorthand_property_identifier" => {
                names.sent.contains(text(node, self.source))
            }
            "member_expression" => {
                let property = field("property").map_or("", |p| text(p, self.source));
                field("object").is_some_and(|o| {
                    self.is_request(o, names) && INPUT.contains(&property) || was(o)
                })
            }
            "subscript_expression" => field("object").is_some_and(was),
            "await_expression"
            | "parenthesized_expression"
            | "non_null_expression"
            | "as_expression"
            | "satisfies_expression"
            | "spread_element"
            | "template_substitution" => inner.next().is_some_and(was),
            "template_string" | "array" | "object" => inner.any(was),
            "pair" => field("value").is_some_and(was),
            "ternary_expression" => ["consequence", "alternative"]
                .iter()
                .any(|side| field(side).is_some_and(was)),
            "binary_expression" => {
                let sign = field("operator").map_or("", |o| text(o, self.source));
                matches!(sign, "??" | "||" | "+")
                    && ["left", "right"].iter().any(|s| field(s).is_some_and(was))
            }
            "call_expression" => {
                let passes_on = self.called(node).is_some_and(|n| PASSES_ON.contains(&n));
                passes_on
                    && (self.object_of(node).is_some_and(was)
                        || arguments(node).into_iter().any(was))
            }
            _ => false,
        }
    }

    /// The name of what `call` calls: `b` for `a.b()`.
    fn called(&self, call: Node<'t>) -> Option<&str> {
        let callee = call.child_by_field_name("function")?;
        let name = match callee.kind() {
            "member_expression" => callee.child_by_field_name("property")?,
            _ => callee,
        };
        Some(text(name, self.source))
    }

    /// `a` for `a.b()`.
    fn object_of(&self, call: Node<'t>) -> Option<Node<'t>> {
        call.child_by_field_name("function")?
            .child_by_field_name("object")
    }

    /// The function that `node` is or names.
    fn function_of(&self, node: Node<'t>) -> Option<Node<'t>> {
        let named = || self.decls.get(text(node, self.source)).copied();
        let function = match node.kind() {
            "identifier" => named()?,
            _ => node,
        };
        is_function_node(function).then_some(function)
    }

    /// Add every name that `pattern` binds.
    fn bind(&self, pattern: Node<'t>, to: &mut BTreeSet<String>) {
        // The default value and the key of a pattern are no names of it.
        let mut left = vec![pattern];
        while let Some(node) = left.pop() {
            match node.kind() {
                "identifier" | "shorthand_property_identifier_pattern" => {
                    to.insert(text(node, self.source).to_string());
                }
                "pair_pattern" => left.extend(node.child_by_field_name("value")),
                "assignment_pattern" | "object_assignment_pattern" => {
                    left.extend(node.child_by_field_name("left"));
                }
                "object_pattern" | "array_pattern" | "rest_pattern" => {
                    let mut cursor = node.walk();
                    left.extend(node.named_children(&mut cursor));
                }
                _ => {}
            }
        }
    }

    /// Add the names that a pattern takes out of the input of a request: `{ data: { uid } }`. Says
    /// whether it takes any.
    fn bind_request(&self, pattern: Node<'t>, names: &mut Names) -> bool {
        if pattern.kind() != "object_pattern" {
            return false;
        }
        let mut cursor = pattern.walk();
        let mut found = false;
        for entry in pattern.named_children(&mut cursor) {
            let key = match entry.kind() {
                "pair_pattern" => entry.child_by_field_name("key"),
                "object_assignment_pattern" => entry.child_by_field_name("left"),
                _ => Some(entry),
            };
            if key.is_some_and(|key| INPUT.contains(&text(key, self.source))) {
                self.bind(entry, &mut names.sent);
                found = true;
            }
        }
        found
    }
}

/// `node` and everything in it, in the order of the text.
fn nodes(node: Node<'_>) -> Vec<Node<'_>> {
    let mut all = Vec::new();
    let mut stack = vec![node];
    let mut seen = HashSet::new();
    while let Some(node) = stack.pop() {
        if !seen.insert(node.id()) {
            continue;
        }
        all.push(node);
        let mut cursor = node.walk();
        let inner: Vec<Node<'_>> = node.named_children(&mut cursor).collect();
        stack.extend(inner.into_iter().rev());
    }
    all
}

/// The next node of this kind around `node`.
fn around<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    std::iter::successors(node.parent(), Node::parent).find(|n| n.kind() == kind)
}

fn arguments(call: Node<'_>) -> Vec<Node<'_>> {
    let Some(list) = call.child_by_field_name("arguments") else {
        return Vec::new();
    };
    let mut cursor = list.walk();
    let args = list.named_children(&mut cursor);
    args.filter(|a| a.kind() != "comment").collect()
}

/// What stands for each parameter of `function`: a name or a pattern, without its type and its default.
fn parameters(function: Node<'_>) -> Vec<Node<'_>> {
    if let Some(only) = function.child_by_field_name("parameter") {
        return vec![only];
    }
    let Some(list) = function.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let mut cursor = list.walk();
    let all = list.named_children(&mut cursor);
    all.filter(|p| p.kind() != "comment")
        .map(|p| {
            let inner = p.child_by_field_name("pattern");
            inner.or_else(|| p.child_by_field_name("left")).unwrap_or(p)
        })
        .collect()
}
