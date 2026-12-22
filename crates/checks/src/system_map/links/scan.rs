//! One pass over a file: which outside things its code uses and which other code of the app it
//! goes on to. Each is kept with the node it stands at, so what a function does is a slice of
//! these lists and no code is read twice.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use camerata_api_types::system_map::{LinkKind, NotDeterminedReason, PartKind};

use super::code::{is_own, Code, Step, GIVES_CLIENT};
use super::{requests, steps, stores, tasks};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Value};
use crate::system_map::outside;
use crate::system_map::sql_text::Tables;

/// Functions of one module that are followed when the whole module is handed on.
const MAX_HANDED: usize = 200;

/// What a place in the code uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum What {
    /// A table, a collection or a cache.
    Store {
        system: Option<&'static str>,
        name: String,
    },
    /// A table by the name its definition has in the code (`db.query.orders`).
    Defined(String),
    /// A model of a Prisma schema (`prisma.order`).
    Model(String),
    Bucket {
        system: &'static str,
        name: String,
    },
    Company(&'static str),
    /// The host of an address that is not one of the calls below.
    Host(String),
    /// A file of the app that the code uses and that is not in the repository.
    NoCode(String),
    /// A step that is not followed: what stands behind it is not shown.
    Step(String),
    /// One of the calls the app side of #1640 lists, with the hosts that its address starts with.
    Call(usize, Vec<String>),
    Message {
        system: &'static str,
        name: String,
    },
    NotShown {
        reason: NotDeterminedReason,
        kind: PartKind,
        subject: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Use {
    pub node: NodeId,
    /// `None` when the code does not show what is done.
    pub link: Option<LinkKind>,
    pub what: What,
    /// Whether the code names it at the place, and nothing was taken from a sign beside it.
    pub sure: bool,
}

/// A table that the code itself defines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Definition {
    pub node: NodeId,
    /// The name in the code: `orders` in `export const orders = pgTable("orders_v2", ...)`.
    pub name: Option<String>,
    pub table: String,
    pub system: Option<&'static str>,
}

/// A job that the code registers: the call, with the function it runs in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Task {
    pub call: NodeId,
    pub system: &'static str,
    /// `None` when the name is put together while the app runs.
    pub name: Option<String>,
    /// Two of these with one name in different files are two.
    pub by_file: bool,
}

#[derive(Debug, Default)]
pub(super) struct FileUses {
    /// By node.
    pub uses: Vec<Use>,
    /// The other code each place goes on to, by node.
    pub next: Vec<(NodeId, At)>,
    pub definitions: Vec<Definition>,
    pub tasks: Vec<Task>,
    /// Functions that run a text of SQL they are given, with the position of the parameter.
    pub runs_sql: Vec<(At, usize)>,
    /// Outside services whose use is shown, whether or not a link comes of it.
    pub companies: BTreeSet<&'static str>,
}

/// The calls of the app side by the node they are.
pub(super) type Calls = HashMap<At, Vec<usize>>;

/// What the pass over every file may look at.
pub(super) struct Known<'p, 's> {
    pub code: Code<'p, 's>,
    pub calls: Calls,
    /// Whether the app has the Supabase library at all.
    pub has_supabase: bool,
    /// Whether it has Mongoose.
    pub has_mongoose: bool,
    /// The models of its Prisma schemas, as the client names them, with the model of each relation.
    pub models: BTreeMap<String, BTreeMap<String, String>>,
    /// The names of the methods that the classes of the app have.
    pub methods: HashSet<&'s str>,
    /// The names of the functions that its objects hold.
    pub given_out: HashSet<&'s str>,
    /// Files that import a package which reaches a store or a service.
    pub uses_a_service: HashSet<FileId>,
}

/// Collects what one file uses.
pub(super) struct Scan<'k, 'p, 's> {
    pub known: &'k Known<'p, 's>,
    pub code: Code<'p, 's>,
    pub out: FileUses,
}

/// The uses of a text of SQL that runs at `node`.
pub(super) fn uses_of_sql(node: NodeId, tables: Tables, system: Option<&'static str>) -> Vec<Use> {
    let one = |link, what| Use {
        node,
        link,
        what,
        sure: true,
    };
    let mut out = Vec::new();
    if tables.open {
        out.push(one(
            None,
            What::NotShown {
                reason: NotDeterminedReason::NameBuiltAtRunTime,
                kind: PartKind::Store,
                subject: None,
            },
        ));
    }
    for (link, names) in [
        (LinkKind::Reads, tables.reads),
        (LinkKind::Writes, tables.writes),
    ] {
        let store = |name| one(Some(link.clone()), What::Store { system, name });
        out.extend(names.into_iter().map(store));
    }
    out
}

impl<'s> Scan<'_, '_, 's> {
    pub(super) fn uses(&mut self, at: At, link: impl Into<Option<LinkKind>>, what: What) {
        self.uses_if(at, link, what, true);
    }

    pub(super) fn uses_if(
        &mut self,
        at: At,
        link: impl Into<Option<LinkKind>>,
        what: What,
        sure: bool,
    ) {
        self.out.uses.push(Use {
            node: at.node,
            link: link.into(),
            what,
            sure,
        });
    }

    pub(super) fn not_shown(
        &mut self,
        at: At,
        link: impl Into<Option<LinkKind>>,
        reason: NotDeterminedReason,
        kind: PartKind,
        subject: Option<String>,
    ) {
        let what = What::NotShown {
            reason,
            kind,
            subject,
        };
        self.uses(at, link, what);
    }

    /// The tables of a text of SQL.
    pub(super) fn sql(&mut self, at: At, tables: Tables, system: Option<&'static str>) {
        self.out.uses.extend(uses_of_sql(at.node, tables, system));
    }

    pub(super) fn goes_to(&mut self, from: At, value: Value<'s>) {
        match value {
            Value::Code(to) => {
                // A function, a call that gives one, and what may hold one: an object, a list or
                // the two sides of `a ?? b`.
                let holds_none = matches!(
                    self.code.kind(to),
                    "string" | "template_string" | "number" | "regex" | "true" | "false" | "null"
                );
                if !holds_none && to != from {
                    self.out.next.push((from.node, to));
                }
            }
            // `import * as orders` handed on as an object of functions.
            Value::Module(file) => {
                let exports = self.code.program.module(file).map(|m| &m.exports);
                let mut names: Vec<&str> = exports
                    .into_iter()
                    .flat_map(|e| e.keys())
                    .copied()
                    .collect();
                names.sort_unstable();
                for name in names.into_iter().take(MAX_HANDED) {
                    if let Value::Code(to) = self.code.program.exported(file, name) {
                        if self.code.is_function(to) {
                            self.out.next.push((from.node, to));
                        }
                    }
                }
            }
            // `new Orders()` runs its constructor. A method runs where it is called.
            Value::Instance(class) => {
                let constructor = self.code.child(class, "body").and_then(|body| {
                    self.code.children(body).into_iter().find(|m| {
                        let name = self.code.child(*m, "name");
                        name.is_some_and(|n| self.code.text(n) == "constructor")
                    })
                });
                if let Some(to) = constructor {
                    self.out.next.push((from.node, to));
                }
            }
            _ => {}
        }
    }
}

pub(super) fn file(known: &Known<'_, '_>, file: FileId) -> FileUses {
    let code = known.code;
    let Some(module) = code.program.module(file) else {
        return FileUses::default();
    };
    let mut scan = Scan {
        known,
        code,
        out: FileUses::default(),
    };
    let tree = &module.tree;
    for node in tree.subtree(tree.root()) {
        let at = At { file, node };
        for i in known.calls.get(&at).into_iter().flatten() {
            let hosts = requests::hosts(code, at);
            scan.uses(at, LinkKind::Calls, What::Call(*i, hosts));
        }
        match tree.kind(node) {
            "call_expression" => {
                call(&mut scan, at);
            }
            "new_expression" => {
                stores::command(&mut scan, at);
                requests::opened(&mut scan, at);
                tasks::made(&mut scan, at);
                if let Some(class) = code.child(at, "constructor") {
                    steps::handed(&mut scan, at, class);
                }
                let value = code.program.value(at);
                scan.goes_to(at, value);
            }
            "subscript_expression" => steps::by_key(&mut scan, at),
            "jsx_opening_element" | "jsx_self_closing_element" => {
                if let Some(name) = code.child(at, "name") {
                    element(&mut scan, at, name);
                }
            }
            "identifier" | "member_expression" | "shorthand_property_identifier"
                if is_handed_on(code, at) =>
            {
                match code.program.value(at) {
                    // `ids.map(this.remove)` in an object.
                    Value::Unknown => {
                        for value in code.values(at) {
                            scan.goes_to(at, value);
                        }
                    }
                    value => scan.goes_to(at, value),
                }
            }
            _ => {}
        }
    }
    scan.out.uses.sort_by_key(|u| u.node);
    scan.out.next.sort();
    scan.out.next.dedup();
    scan.out
}

/// Whether the name at `at` is handed to something that may run it. It is, unless the place is one
/// where a name is only declared, compared, read from or called: what a call runs is followed from
/// the call.
fn is_handed_on(code: Code<'_, '_>, at: At) -> bool {
    if code.kind(at) == "shorthand_property_identifier" {
        return true;
    }
    let Some(around) = code.around(at) else {
        return false;
    };
    let is = |field: &str| code.child(around, field).map(|n| code.bare(n)) == Some(at);
    match code.kind(around) {
        "arguments"
        | "array"
        | "arrow_function"
        | "assignment_pattern"
        | "await_expression"
        | "jsx_expression"
        | "object_assignment_pattern"
        | "return_statement"
        | "spread_element"
        | "yield_expression" => !is("left") && !is("parameter"),
        "binary_expression" => {
            let sign = code.child(around, "operator").map_or("", |o| code.text(o));
            matches!(sign, "||" | "&&" | "??" | "")
        }
        "ternary_expression" => !is("condition"),
        "pair" | "public_field_definition" | "field_definition" => is("value"),
        "assignment_expression" | "augmented_assignment_expression" => is("right"),
        _ => false,
    }
}

fn element(scan: &mut Scan<'_, '_, '_>, at: At, name: At) {
    let value = scan.code.program.value(name);
    if let Value::Outside(outside) = &value {
        if let Some(company) = outside::by_js_package(outside.specifier) {
            scan.out.companies.insert(company);
            scan.uses(at, LinkKind::Calls, What::Company(company));
        }
    }
    if let Some(file) = missing_file(scan.code, name) {
        scan.uses(at, LinkKind::Calls, What::NoCode(file));
    }
    scan.goes_to(at, value);
}

fn call(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let program = code.program;
    if let Some(function) = code.child(at, "function") {
        let value = program.value(function);
        // A module is no function: what is called is one of its exports.
        if !matches!(value, Value::Module(_)) {
            scan.goes_to(at, value);
        }
        steps::handed(scan, at, function);
    }
    loaded(scan, at);
    // Each reader takes the calls it knows. What is left may be a call of an outside service.
    if tasks::call(scan, at) || stores::call(scan, at) || requests::call(scan, at) {
        return;
    }
    if let Some(file) = code
        .child(at, "function")
        .and_then(|f| missing_file(code, f))
    {
        scan.uses(at, LinkKind::Calls, What::NoCode(file));
        return;
    }
    company(scan, at);
    steps::call(scan, at);
}

/// The file of the app that `at` comes from when it is not in the repository: `orders` or
/// `orders.list`.
fn missing_file(code: Code<'_, '_>, mut at: At) -> Option<String> {
    for _ in 0..24 {
        if let Value::Outside(outside) = code.program.value(at) {
            let file = outside.specifier.trim_start_matches(['.', '/']);
            return is_own(outside.specifier).then(|| file.to_string());
        }
        at = code.member(code.bare(at))?.0;
    }
    None
}

/// `import("./x")` in the code of a component that is loaded late.
fn loaded(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let is_import = code
        .child(at, "function")
        .is_some_and(|f| code.kind(f) == "import");
    if !is_import {
        return;
    }
    let value = code.program.value(at);
    let Value::Module(file) = value else {
        return scan.goes_to(at, value);
    };
    // `.then((m) => m.Panel)`
    let Some(Step { name: "then", call }) = code.chain(at).into_iter().next() else {
        return;
    };
    let Some(then) = code.arguments(call).first().copied() else {
        return;
    };
    let Some(module) = code.program.module(at.file) else {
        return;
    };
    let names: BTreeSet<&str> = module
        .tree
        .subtree(then.node)
        .filter_map(|node| {
            let (object, name) = code.member(At {
                file: at.file,
                node,
            })?;
            matches!(code.program.value(object), Value::Param(..)).then_some(name)
        })
        .collect();
    for name in names {
        let value = code.program.exported(file, name);
        scan.goes_to(at, value);
    }
}

/// Functions of a package that make or set up a client and talk to nobody yet.
fn only_sets_up(name: &str) -> bool {
    if GIVES_CLIENT.contains(&name) {
        return true;
    }
    const STARTS: &[&str] = &[
        "create", "init", "config", "set", "load", "with", "define", "is", "register",
    ];
    const NAMES: &[&str] = &[
        "default",
        "getApp",
        "getApps",
        "getAuth",
        "getStorage",
        "getMessaging",
        "getAnalytics",
        "getFunctions",
        "getFirestore",
        "getDatabase",
        "cert",
        "neon",
    ];
    let starts = |s: &&str| {
        name.strip_prefix(*s)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(|c: char| c.is_uppercase()))
    };
    NAMES.contains(&name) || STARTS.iter().any(starts)
}

fn company(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let Some(function) = code.child(at, "function") else {
        return;
    };
    let Some(origin) = code.origin(function) else {
        return;
    };
    let company = outside::by_js_package(origin.specifier);
    let store = stores::not_read(origin.specifier);
    if company.is_none() && store.is_none() {
        return;
    }
    let sets_up = |path: &[&str]| path.last().is_none_or(|name| only_sets_up(name));
    if origin.direct.as_deref().is_some_and(sets_up) {
        return;
    }
    // `s3.send(new PutObjectCommand(...))` is a use of the bucket, which was read with the command.
    if stores::sends_command(code, at) {
        return;
    }
    // `stripe.charges.create(...).then(...)`: the first call of a chain is the one that counts.
    let mut inner = code.method(at).map(|(object, _)| object);
    for _ in 0..24 {
        let Some(one) = inner else { break };
        let one = code.bare(one);
        if code.kind(one) == "call_expression" {
            let from = code.child(one, "function").and_then(|f| code.origin(f));
            let counts = from.is_some_and(|o| !o.direct.as_deref().is_some_and(sets_up));
            if counts {
                return;
            }
        }
        inner = code
            .child(one, "object")
            .or_else(|| code.method(one).map(|(object, _)| object));
    }
    let Some(company) = company else {
        let reason = NotDeterminedReason::ActionNotShown;
        let library = store.map(str::to_string);
        return scan.not_shown(at, None, reason, PartKind::Store, library);
    };
    scan.out.companies.insert(company);
    let name = code.method(at).map(|(_, name)| name);
    // The company called the app, and this checks that it was the company.
    let link = if matches!(name, Some("constructEvent" | "constructEventAsync")) {
        LinkKind::Handles
    } else {
        LinkKind::Calls
    };
    let one_of = companies(code, function);
    if one_of.len() > 1 {
        // `const mail = isTest ? new Resend() : new Postmark()`: the code shows no more than that
        // it is one of them.
        for company in one_of {
            scan.out.companies.insert(company);
            scan.uses_if(at, LinkKind::Calls, What::Company(company), false);
        }
        return;
    }
    scan.uses(at, link, What::Company(company));
}

/// The companies behind every value that the object of `client.emails.send` may have.
fn companies(code: Code<'_, '_>, function: At) -> BTreeSet<&'static str> {
    let mut object = code.bare(function);
    for _ in 0..24 {
        match code.member(object) {
            Some((next, _)) => object = code.bare(next),
            None => break,
        }
    }
    let values = code.values(object).into_iter();
    let of_value = |value| match value {
        Value::Code(made) => code.origin(made),
        _ => None,
    };
    values
        .filter_map(of_value)
        .filter_map(|o| outside::by_js_package(o.specifier))
        .collect()
}
