//! Reading a call as data work: which table it touches, what it does there, and through which
//! client. The client decides who is asked for permission: a direct connection or a client with
//! the secret key skips the database's own rules, a client with the visitor's session does not.

use std::collections::{BTreeSet, HashSet};

use super::facts::{Call, CallKind, Dep, Func, Shape};
use super::flow::{Id, Target, World};
use super::words::{self, Op};

/// One read or change of data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DataOp {
    pub op: Op,
    pub table: Option<String>,
    pub source: Source,
    /// What the whole statement depends on, its filters included.
    pub deps: BTreeSet<Dep>,
    /// One record, named by the request (`params.id`, a form field).
    pub by_id: bool,
    /// The record is asked for with a token of its own (a share link).
    pub by_token: bool,
    /// The row is found by a token and by nothing else that is easier to guess.
    pub found_by_token: bool,
    /// Only the number of rows is asked for.
    pub counts: bool,
    /// It takes rows away or writes over them, and does more than add one to a number.
    pub overwrites: bool,
    /// Something says which rows: `where: { name }`.
    pub has_filter: bool,
}

/// Through what the data is reached.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Source {
    /// A database connection of the app itself: the database asks nobody.
    Direct,
    /// A Supabase client.
    Supabase {
        client: Client,
        thing: Thing,
        schema: Option<String>,
    },
    /// A Supabase client in parameter slot `.0` of the function.
    Handed(HandedClient),
    /// Firebase's browser library: the project's security rules decide.
    SecurityRules,
    /// Another service, asked with a secret of the app.
    Service,
}

/// A Supabase client a caller hands in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct HandedClient {
    pub slot: usize,
    pub thing: Thing,
    pub schema: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Thing {
    Table,
    Function,
    Bucket,
}

/// Whose rights a Supabase client has.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Client {
    /// The visitor's session, or nobody's: row level security decides.
    Visitor,
    /// The secret key: row level security is skipped.
    Secret,
    /// The code does not say, with the reason.
    Unclear(String),
}

const SQL_CALLS: &[&str] = &[
    "sql",
    "query",
    "$queryRaw",
    "$executeRaw",
    "$queryRawUnsafe",
    "$executeRawUnsafe",
    "execute",
    "raw",
    "unsafe",
    "prepare",
    "one",
    "any",
    "many",
    "manyOrNone",
    "oneOrNone",
    "none",
    "run",
    "all",
    "queryObject",
];
const DB_NAMES: &[&str] = &[
    "db",
    "tx",
    "trx",
    "database",
    "drizzle",
    "conn",
    "connection",
];
/// `from` on these builds a value and reads no table.
const NOT_A_TABLE: &[&str] = &[
    "Array",
    "Buffer",
    "Object",
    "Uint8Array",
    "String",
    "Readable",
    "Set",
    "Map",
    "Observable",
];

/// Read a call as data work, or `None` when it is something else.
pub(super) fn read(world: &World<'_>, id: Id, index: usize) -> Option<DataOp> {
    let func = world.func(id);
    let call = &func.calls[index];
    let last = call.last();
    let direct = |op, table: Option<String>| Some(finish(func, index, op, table, Source::Direct));

    if call.path.len() >= 3 {
        let table = &call.path[call.path.len() - 2];
        // `createHash('sha256').update(text)`: a call is no table.
        let is_called = call.on.is_some_and(|c| {
            func.calls[c].path.len() + 1 == call.path.len() && func.calls[c].last() == table
        });
        // `prisma.invoice.findMany`, `db.query.invoices.findMany`.
        if let Some(op) = words::prisma_op(last).filter(|_| !is_called) {
            let source = if asks_a_service(world, id, call) {
                Source::Service
            } else {
                Source::Direct
            };
            return Some(finish(func, index, op, Some(table.clone()), source));
        }
        if call.path.iter().any(|p| p == "admin")
            && call.path.iter().any(|p| p == "auth")
            && matches!(
                last,
                "listUsers" | "getUserById" | "updateUserById" | "deleteUser" | "createUser"
            )
        {
            let op = if last.starts_with("get") || last.starts_with("list") {
                Op::Read
            } else {
                Op::Change
            };
            return direct(op, Some("users".to_string()));
        }
    }
    if last == "from" && call.path.len() > 1 && !NOT_A_TABLE.contains(&call.root()) {
        if let Some(table) = call.strings.first() {
            let thing = if call.path.iter().any(|p| p == "storage") {
                Thing::Bucket
            } else {
                Thing::Table
            };
            return supabase(world, id, index, table.clone(), thing);
        }
        if call.path.iter().any(|p| p.starts_with("select")) {
            return direct(Op::Read, table_name(call));
        }
    }
    if last == "rpc" && call.path.len() > 1 {
        let name = call.strings.first()?.clone();
        return supabase(world, id, index, name, Thing::Function);
    }
    if call.path.len() > 1 && matches!(last, "insert" | "update" | "delete") {
        let table = table_name(call)?;
        let chained = chain(func, index)
            .iter()
            .any(|c| matches!(c.last(), "values" | "set" | "where" | "returning"));
        if chained || DB_NAMES.contains(&call.root()) {
            let op = if last == "insert" {
                Op::Create
            } else {
                Op::Change
            };
            return direct(op, Some(table));
        }
    }
    if let Some(op) = match last {
        "selectFrom" => Some(Op::Read),
        "insertInto" => Some(Op::Create),
        "updateTable" | "deleteFrom" => Some(Op::Change),
        _ => None,
    } {
        return direct(op, Some(call.strings.first()?.clone()));
    }
    if SQL_CALLS.contains(&last) {
        if let Some((op, table)) = read_sql(&call.first_text) {
            return direct(op, table);
        }
    }
    if matches!(last, "collection" | "collectionGroup" | "doc") {
        let firebase_client = matches!(world.target(id, call),
            Target::External { specifier, .. } if specifier == "firebase/firestore");
        if firebase_client || last != "doc" {
            let table = call.strings.first()?.clone();
            let source = if firebase_client {
                Source::SecurityRules
            } else {
                Source::Direct
            };
            let op = operation(func, index);
            return Some(finish(func, index, op, Some(table), source));
        }
    }
    if call.path.len() == 2 {
        if let Some(op) = words::model_op(last) {
            if let Some(table) = is_model(world, id, call.root()) {
                return direct(op, Some(table));
            }
        }
    }
    if last == "save" {
        if let Some((op, table)) = saved(world, id, call) {
            return direct(op, Some(table));
        }
    }
    if call.kind == CallKind::Call && matches!(call.root(), "fetch" | "axios" | "ky" | "got") {
        return service(func, index);
    }
    None
}

/// The record that `save` writes: a new one (`new Invoice(form)`) or one that was read before.
fn saved(world: &World<'_>, id: Id, call: &Call) -> Option<(Op, String)> {
    let func = world.func(id);
    let from = call
        .on
        .or_else(|| func.var_calls.get(call.root()).copied())?;
    let made = &func.calls[from];
    let op = match made.kind {
        CallKind::New if made.path.len() == 1 => Op::Create,
        CallKind::Call if made.path.len() == 2 && words::model_op(made.last()).is_some() => {
            Op::Change
        }
        _ => return None,
    };
    Some((op, is_model(world, id, made.root())?))
}

/// Whether a call is made on the client of another service (`stripe.customers.update`): what its
/// client is made of comes from packages, and none of them is a database.
fn asks_a_service(world: &World<'_>, id: Id, call: &Call) -> bool {
    let mut origin = Origin {
        world,
        packages: Vec::new(),
        seen: HashSet::new(),
    };
    match call.on.map(|c| &world.func(id).calls[c]) {
        Some(made) if made.path.len() == 1 => origin.made(id, made, 0),
        _ => origin.named(id, call.root(), 0),
    }
    let packages = origin.packages;
    !packages.is_empty() && !packages.iter().any(|p| words::is_database_package(p))
}

/// The packages a client is made with.
struct Origin<'w, 'a> {
    world: &'w World<'a>,
    packages: Vec<String>,
    seen: HashSet<Id>,
}

impl Origin<'_, '_> {
    fn named(&mut self, id: Id, name: &str, depth: usize) {
        let world = self.world;
        let func = world.func(id);
        if func.locals.contains(name) && !func.is_value {
            if let Some(&c) = func.var_calls.get(name) {
                self.made(id, &func.calls[c], depth + 1);
            }
            return;
        }
        self.follow(world.top_level(id.0, name), depth);
    }

    fn made(&mut self, id: Id, made: &Call, depth: usize) {
        let to = if made.kind == CallKind::New && made.path.len() == 1 {
            self.world.top_level(id.0, made.root())
        } else {
            self.world.target(id, made)
        };
        self.follow(to, depth);
    }

    fn follow(&mut self, to: Target, depth: usize) {
        match to {
            Target::External { specifier, .. } => self.packages.push(specifier),
            // Code that is not there is a generated database client most of the time.
            Target::Missing { .. } => self.packages.push("database".to_string()),
            Target::Func(f) if depth <= 6 && self.seen.insert(f) => {
                let world = self.world;
                for call in &world.func(f).calls {
                    if matches!(call.kind, CallKind::Call | CallKind::New) {
                        self.made(f, call, depth + 1);
                    }
                }
            }
            _ => {}
        }
    }
}

fn table_name(call: &Call) -> Option<String> {
    match &call.args.first()?.shape {
        Shape::Path(p) => p.last().cloned(),
        _ => None,
    }
}

/// The calls made on the result of `index`: `.insert(...)`, `.eq(...)`, `.single()`.
fn chain(func: &Func, index: usize) -> Vec<&Call> {
    let mut out = Vec::new();
    let mut at = index;
    while let Some((next, call)) = func
        .calls
        .iter()
        .enumerate()
        .find(|(i, c)| c.on == Some(at) && *i != at)
    {
        out.push(call);
        at = next;
        if out.len() > 40 {
            break;
        }
    }
    out
}

fn operation(func: &Func, index: usize) -> Op {
    chain(func, index)
        .iter()
        .find_map(|c| words::chain_op(c.last()))
        .unwrap_or(Op::Read)
}

fn finish(func: &Func, index: usize, op: Op, table: Option<String>, source: Source) -> DataOp {
    let mut deps = func.calls[index].arg_deps.clone();
    let mut text = func.calls[index].args_text.to_ascii_lowercase();
    for c in chain(func, index) {
        deps.extend(c.arg_deps.iter().copied());
        text.push(' ');
        text.push_str(&c.args_text.to_ascii_lowercase());
    }
    let named_by_request = ["params", "formdata", "body", "input", "query.", "id"]
        .iter()
        .any(|w| text.contains(w));
    let found_by_token = op == Op::Read && {
        let filter = text.find("where").map(|at| &text[at..]).unwrap_or_default();
        let end = ["select:", "include:", "with:", "columns:"]
            .iter()
            .filter_map(|w| filter.find(w))
            .min()
            .unwrap_or(filter.len());
        filter[..end].contains("token")
            || chain(func, index).iter().any(|c| {
                matches!(c.last(), "eq" | "match" | "where")
                    && c.args_text.to_ascii_lowercase().contains("token")
            })
    };
    DataOp {
        overwrites: op == Op::Change && !text.contains("increment"),
        op,
        found_by_token,
        has_filter: !func.calls[index].args.is_empty(),
        counts: matches!(
            func.calls[index].last(),
            "count" | "countDocuments" | "estimatedDocumentCount" | "$count"
        ),
        // `db[kind]`: which table it is, is worked out while the app runs.
        table: table.filter(|t| t.starts_with(|c: char| c.is_alphanumeric() || c == '_')),
        source,
        deps,
        by_id: named_by_request && (text.contains("id") || op != Op::Create),
        by_token: ["token", "hash", "signature"]
            .iter()
            .any(|w| text.contains(w)),
    }
}

fn supabase(world: &World<'_>, id: Id, index: usize, name: String, thing: Thing) -> Option<DataOp> {
    let func = world.func(id);
    let call = &func.calls[index];
    if thing == Thing::Bucket
        && !chain(func, index).iter().any(|c| {
            matches!(
                c.last(),
                "download"
                    | "list"
                    | "createSignedUrl"
                    | "createSignedUrls"
                    | "upload"
                    | "remove"
                    | "update"
                    | "move"
            )
        })
    {
        return None;
    }
    // `supabase.schema('billing').from('invoices')`.
    let schema = call
        .on
        .map(|c| &func.calls[c])
        .filter(|c| c.last() == "schema")
        .and_then(|c| c.strings.first().cloned());
    let source = match trace(world, id, call, 0) {
        Traced::Client(client) => Source::Supabase {
            client,
            thing,
            schema,
        },
        Traced::Slot(slot) => Source::Handed(HandedClient {
            slot,
            thing,
            schema,
        }),
    };
    let op = operation(func, index);
    Some(finish(func, index, op, Some(name), source))
}

enum Traced {
    Client(Client),
    Slot(usize),
}

fn unclear(why: impl Into<String>) -> Traced {
    Traced::Client(Client::Unclear(why.into()))
}

const HANDED_IN: &str =
    "the database client is handed in and the code does not show whose rights it has";

/// Find the client a call is made on.
fn trace(world: &World<'_>, id: Id, call: &Call, depth: usize) -> Traced {
    let func = world.func(id);
    // `(await createClient()).from('invoices')`.
    let mut base = call.on;
    while let Some(b) = base {
        let c = &func.calls[b];
        if c.path.len() == 1 {
            return Traced::Client(made_by(world, id, b, depth));
        }
        base = c.on;
    }
    trace_path(world, id, &call.path, depth)
}

fn trace_path(world: &World<'_>, id: Id, path: &[String], depth: usize) -> Traced {
    let func = world.func(id);
    let Some(root) = path.first() else {
        return unclear(HANDED_IN);
    };
    if depth > 10 {
        return unclear(HANDED_IN);
    }
    if func.locals.contains(root) && !func.is_value {
        if let Some(&c) = func.var_calls.get(root) {
            return Traced::Client(made_by(world, id, c, depth + 1));
        }
        if let Some(p) = func.var_paths.get(root).filter(|p| p.first() != Some(root)) {
            return trace_path(world, id, p, depth + 1);
        }
        if let Some(slot) = func.params.iter().position(|p| &p.name == root) {
            return Traced::Slot(slot);
        }
        // `const { supabase } = await getContext()`: the one call it came from.
        return unclear(HANDED_IN);
    }
    match world.top_level(id.0, root) {
        Target::Func(def) => Traced::Client(made_in(world, def, depth + 1)),
        Target::Missing { from, .. } => unclear(format!(
            "the database client comes from `{from}`, and that code is not in what was inspected"
        )),
        _ => unclear(HANDED_IN),
    }
}

/// The client a caller put into parameter `slot` of `callee`.
pub(super) fn hand_over(
    world: &World<'_>,
    id: Id,
    call: &Call,
    callee: Id,
    handed: HandedClient,
) -> Source {
    let traced = (|| {
        let slot = world.func(callee).params.get(handed.slot)?;
        let arg = call.args.get(slot.position)?;
        let arg = match (&slot.key, &arg.shape) {
            (Some(key), Shape::Object(pairs)) => &pairs.iter().find(|(k, _)| k == key)?.1,
            (Some(_), _) => return None,
            (None, _) => arg,
        };
        match &arg.shape {
            Shape::Call(c) => Some(Traced::Client(made_by(world, id, *c, 0))),
            Shape::Path(p) => Some(trace_path(world, id, p, 0)),
            _ => None,
        }
    })()
    .unwrap_or_else(|| unclear(HANDED_IN));
    match traced {
        Traced::Client(client) => Source::Supabase {
            client,
            thing: handed.thing,
            schema: handed.schema,
        },
        Traced::Slot(slot) => Source::Handed(HandedClient { slot, ..handed }),
    }
}

/// The client that call `index` makes.
fn made_by(world: &World<'_>, id: Id, index: usize, depth: usize) -> Client {
    if depth > 10 {
        return Client::Unclear(HANDED_IN.to_string());
    }
    let call = &world.func(id).calls[index];
    match world.target(id, call) {
        Target::External { specifier, name } if specifier.starts_with("@supabase/") => {
            by_key(world, id, call, &name)
        }
        Target::Func(f) => made_in(world, f, depth + 1),
        Target::Missing { from, .. } => Client::Unclear(format!(
            "the database client comes from `{from}`, and that code is not in what was inspected"
        )),
        _ => Client::Unclear(HANDED_IN.to_string()),
    }
}

/// The client that a function (or a constant) makes.
fn made_in(world: &World<'_>, id: Id, depth: usize) -> Client {
    if depth > 10 {
        return Client::Unclear(HANDED_IN.to_string());
    }
    let func = world.func(id);
    let mut seen: Vec<Client> = Vec::new();
    for (i, call) in func.calls.iter().enumerate() {
        if call.path.len() != 1 || matches!(call.kind, CallKind::Jsx) {
            continue;
        }
        let made = match world.target(id, call) {
            Target::External { specifier, .. }
                if specifier.starts_with("@supabase/") && call.kind != CallKind::Passed =>
            {
                made_by(world, id, i, depth + 1)
            }
            Target::Func(f) if f != id => match made_in(world, f, depth + 1) {
                Client::Unclear(w) if w == HANDED_IN => continue,
                c => c,
            },
            _ => continue,
        };
        if !seen.contains(&made) {
            seen.push(made);
        }
    }
    match seen.len() {
        0 => Client::Unclear(HANDED_IN.to_string()),
        1 => seen.remove(0),
        _ => Client::Unclear(
            "the function that makes the database client makes more than one kind".to_string(),
        ),
    }
}

const SECRET_WORDS: &[&str] = &["servicerole", "secret", "servicekey", "adminkey"];
const OPEN_WORDS: &[&str] = &["anon", "publishable", "publickey"];

/// Which key a client is made with.
fn by_key(world: &World<'_>, id: Id, call: &Call, name: &str) -> Client {
    let says = |text: &str, list: &[&str]| {
        let t = text.to_ascii_lowercase().replace('_', "");
        list.iter().any(|w| t.contains(w))
    };
    let direct = &call.args_text;
    let (mut secret, mut open) = (says(direct, SECRET_WORDS), says(direct, OPEN_WORDS));
    if !secret && !open {
        // The key is a constant of its own: read what that one was given.
        let func = world.func(id);
        let mut words: BTreeSet<String> = BTreeSet::new();
        for arg in &call.args {
            let Shape::Path(p) = &arg.shape else { continue };
            if let Some(root) = p.first() {
                if func.locals.contains(root) {
                    words.extend(func.key_words.iter().cloned());
                } else if let Target::Func(def) = world.top_level(id.0, root) {
                    words.extend(world.func(def).key_words.iter().cloned());
                }
            }
        }
        secret = words.iter().any(|w| says(w, SECRET_WORDS));
        open = words.iter().any(|w| says(w, OPEN_WORDS));
    }
    let takes_no_key = matches!(
        name,
        "createServerComponentClient"
            | "createRouteHandlerClient"
            | "createServerActionClient"
            | "createMiddlewareClient"
            | "createPagesServerClient"
            | "createServerSupabaseClient"
    );
    match (secret, open) {
        // The caller's own token in the `Authorization` header replaces the key's rights.
        (true, false) if says(direct, &["authorization"]) => Client::Unclear(
            "the database client is made with the secret key and a token of its own".to_string(),
        ),
        (true, false) => Client::Secret,
        (false, true) => Client::Visitor,
        (false, false) if takes_no_key => Client::Visitor,
        _ => Client::Unclear(
            "the code does not say which key the database client is made with".to_string(),
        ),
    }
}

/// `Invoice` made by `mongoose.model('Invoice', ...)`, or a class that extends `Model`.
fn is_model(world: &World<'_>, id: Id, root: &str) -> Option<String> {
    if !root.chars().next()?.is_ascii_uppercase() {
        return None;
    }
    match world.top_level(id.0, root) {
        Target::Func(def) => world
            .func(def)
            .calls
            .iter()
            .any(|c| matches!(c.last(), "model" | "define"))
            .then(|| root.to_string()),
        _ => None,
    }
}

/// A request to another service that carries a secret of the app.
fn service(func: &Func, index: usize) -> Option<DataOp> {
    let call = &func.calls[index];
    let text = call.args_text.to_ascii_lowercase();
    let secret = |t: &str| {
        ["secret", "api_key", "apikey", "token", "service_key"]
            .iter()
            .any(|w| t.contains(w))
    };
    let in_place = text.contains("env") && secret(&text);
    let by_name = text.contains("headers")
        && func
            .key_words
            .iter()
            .any(|w| w.chars().all(|c| !c.is_ascii_lowercase()) && secret(&w.to_ascii_lowercase()));
    if !in_place && !by_name {
        return None;
    }
    let table = call
        .first_text
        .trim_matches(|c| matches!(c, '`' | '"' | '\''))
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('/')
        .find(|s| !s.is_empty() && !s.contains(['$', '{', '}', ':', '.']))
        .map(str::to_string);
    let says = |m: &str| text.contains(&format!("'{m}'")) || text.contains(&format!("\"{m}\""));
    let op = if says("post") {
        Op::Create
    } else if ["put", "patch", "delete"].into_iter().any(says) {
        Op::Change
    } else {
        Op::Read
    };
    Some(finish(func, index, op, table, Source::Service))
}

/// `select ... from invoices where ...`: the operation and the first table.
fn read_sql(text: &str) -> Option<(Op, Option<String>)> {
    let clean = text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '`' | '"' | '\''));
    let words: Vec<&str> = clean.split_whitespace().take(400).collect();
    let verb = words.first()?.to_ascii_lowercase();
    let (op, before) = match verb.as_str() {
        "select" | "with" => (Op::Read, "from"),
        "insert" => (Op::Create, "into"),
        "update" => (Op::Change, "update"),
        "delete" => (Op::Change, "from"),
        _ => return None,
    };
    let at = words.iter().position(|w| w.eq_ignore_ascii_case(before));
    if at.is_none() && !clean.contains('$') {
        return None;
    }
    let table = at
        .and_then(|i| words.get(i + 1))
        .map(|t| {
            t.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.')
                .replace('"', "")
        })
        .filter(|t| !t.is_empty());
    Some((op, table))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_gives_its_table_and_plain_text_gives_nothing() {
        let sql = |t: &str| read_sql(t).map(|(op, t)| (op, t.unwrap_or_default()));
        assert_eq!(
            sql("`select * from invoices where id = ${id}`"),
            Some((Op::Read, "invoices".into()))
        );
        assert_eq!(
            sql("'INSERT INTO \"orders\" (id) VALUES ($1)'"),
            Some((Op::Create, "orders".into()))
        );
        assert_eq!(
            sql("`UPDATE public.users SET name = 'x'`"),
            Some((Op::Change, "public.users".into()))
        );
        assert_eq!(sql("'Select a file'"), None);
        assert_eq!(sql("''"), None);
    }
}
