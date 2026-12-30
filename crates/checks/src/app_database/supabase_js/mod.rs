//! The queries of supabase-js: `.from("orders").select("id, customers(name)").eq("id", id)` and
//! `.rpc("close_order", { order_id: id })`.
//!
//! Only a call on a client counts that comes from a package of Supabase ([`client`]). One that
//! looks like it and is not traced to it is said ([`NotRead`]).

mod address;
mod by_framework;
mod by_type;
mod callers;
mod chain;
mod changes;
mod checked;
mod client;
mod clients;
mod column;
mod context;
mod filter;
mod items;
mod listed;
mod listeners;
mod made;
mod origin;
mod other_places;
mod plugins;
mod prepared;
mod query;
mod rest;
mod rows;
mod schema;
mod select;
mod typed;

pub(super) use other_places::bare;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::HashMap;

use camerata_api_types::app_database::{
    Asks, Fields, Hides, InSome, Name, NotRead, OfRows, Place, Query, RepoDatabase, Shown,
};

pub(super) use self::address::{is_of_the_address, settle};
use self::address::{Addresses, Project};
use self::callers::Callers;
use self::chain::{chain, Argument, Chain, Link};
use self::client::Client;
use self::clients::Clients;
pub(super) use self::other_places::asks_in_a_bundle;
use self::other_places::{asks_in_text, Signs};
use self::prepared::Prepared;
use self::query::Reading;
use super::Reader;
use crate::client_server::syntax::module::is_class;
use crate::client_server::syntax::module::{Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::text::{plain, Reader as Texts};
use crate::model_calls::skipped;

pub(super) struct SupabaseJs;

/// The reasons a query or a part of it is not shown.
mod reasons {
    pub(super) const BUILT: &str = "the name is put together while the app runs";
    pub(super) const PROJECT: &str =
        "the repo holds more than one Supabase project, and the code does not show which one this \
         client asks";
    pub(super) const SCHEMA: &str = "the code does not show the schema it asks";
    pub(super) const CLIENT: &str = "its client was not traced to a package of Supabase";
    pub(super) const FILE: &str = crate::app_database::FILE_TYPE;
    pub(super) const TAKEN_OUT: &str =
        "the method is taken away from its client, and such a call is not read";
    /// How the coverage line calls it.
    pub(super) const OWN_FILE: &str =
        "calls of functions of the app whose file was not read, with a client,";
    pub(super) const LISTENER: &str = "a listener on the changes of a table is not compared";
    pub(super) const MIXED: &str =
        "a condition decides on the table and on the columns, and the code does not show which go \
         together";
}

/// What a query on a table does first.
const STARTS: &[&str] = &["select", "insert", "update", "upsert", "delete"];

impl Reader for SupabaseJs {
    fn read(&self, files: &[(String, String)]) -> RepoDatabase {
        let mut found = RepoDatabase::default();
        let prepared = Prepared::new(files);
        let types = by_framework::types(files);
        let is_wanted = |path: &str| !skipped(path) || types.contains(path);
        let (program, unread) = Program::read(&prepared.files, is_wanted);
        let signs = Signs::read(&program, files);
        if signs.any {
            // A file that asks for nothing has nothing to lose. What a query elsewhere takes from
            // it is said there.
            let lost = |path: &String, text: &str| Some((*unread.get(path)?, asks_in_text(text)));
            for (path, text) in prepared.files.iter() {
                let Some((reason, true)) = lost(path, text) else {
                    continue;
                };
                // Damage far from every query takes none away.
                if other_places::has_every_ask(&program, path, text) {
                    continue;
                }
                found.queries_not_read.push(whole_file(path, reason));
            }
        }
        let mut listeners = Vec::new();
        let addresses = Addresses::read(&program, files);
        let traced = Clients::new(&program);
        for (file, module) in program.files() {
            let asks = Asking {
                program: &program,
                traced: &traced,
                module,
                file,
                addresses: &addresses,
                signs: &signs,
                clients: RefCell::default(),
            };
            asks.read(&mut found);
            listeners.extend(asks.listeners(&mut found));
        }
        prepared.name_back(&mut found);
        if signs.any {
            let listeners = listeners.into_iter();
            let read = listeners.map(|(path, line)| (prepared.name_of(path), line));
            other_places::by_text(files, &prepared, &read.collect(), &mut found);
        }
        found
    }
}

fn whole_file(path: &str, reason: &str) -> NotRead {
    NotRead {
        more: 0,
        place: Place {
            path: path.to_string(),
            line: 1,
            end_line: 1,
        },
        reason: reason.to_string(),
        hides: Hides::Nothing,
    }
}

/// The queries of one file.
struct Asking<'p, 's> {
    program: &'p Program<'s>,
    traced: &'p Clients<'p, 's>,
    module: &'p Module<'s>,
    file: FileId,
    addresses: &'p Addresses,
    signs: &'p Signs,
    /// The names that were looked up, each once: many queries go through one name.
    clients: RefCell<HashMap<Scoped<'s>, Option<Client>>>,
}

/// One call on a client.
struct Asked<'c> {
    /// `from` or `rpc`.
    method: &'c str,
    call: NodeId,
    first: NodeId,
    second: Option<NodeId>,
    client: &'c Client,
}

/// A call of the function around a query, with the table that it names.
struct OfCaller {
    call: At,
    table: Shown<Name>,
}

impl<'s> Asking<'_, 's> {
    fn here(&self, node: NodeId) -> At {
        At {
            file: self.file,
            node,
        }
    }

    fn read(&self, found: &mut RepoDatabase) {
        self.given_away(found);
        for method in ["from", "rpc"] {
            for member in self.module.members_called(method) {
                self.member(method, *member, found);
            }
            for name in self.module.taken_as(method) {
                for at in other_places::taken_out(self.traced, self.here(*name), method) {
                    found
                        .queries_not_read
                        .push(self.not_read(at.node, reasons::TAKEN_OUT));
                }
            }
        }
    }

    /// A client that goes into a package: what that asks the database for is in no file here.
    fn given_away(&self, found: &mut RepoDatabase) {
        for part in other_places::parts_of_packages(self.program, self.file) {
            if !part.given.iter().any(|one| self.client(*one).is_some()) {
                continue;
            }
            found.queries_not_read.push(match part.is_shown {
                true => self.given_to(part.name, part.tag),
                false => {
                    let to = part.name;
                    let why = "the code does not show where that comes from";
                    self.not_read(part.tag, &format!("its client goes into `{to}`, and {why}"))
                }
            });
        }
        for call in &self.module.calls {
            let Some(to) = other_places::package_called(self.program, self.here(*call)) else {
                continue;
            };
            let arguments = self.module.arguments(*call).into_iter();
            let mut parts = arguments.flat_map(|a| other_places::own_values(self.module, a));
            if !parts.any(|part| self.client(part).is_some()) {
                continue;
            }
            match to.is_own {
                true => {
                    let place = self.not_read(*call, reasons::OWN_FILE).place;
                    found.leave_out(reasons::OWN_FILE, &place);
                }
                false => found.queries_not_read.push(self.given_to(to.name, *call)),
            }
        }
    }

    fn given_to(&self, to: &str, at: NodeId) -> NotRead {
        let reason = format!("its client goes into `{to}`, and what that asks for is not read");
        self.not_read(at, &reason)
    }

    /// `supabase.from` or `supabase.rpc`, most often with a call.
    fn member(&self, method: &str, member: NodeId, found: &mut RepoDatabase) {
        let tree = &self.module.tree;
        let Some(object) = tree.child(member, "object") else {
            return;
        };
        if self.is_storage(object) {
            return;
        }
        // `(supabase.rpc as any)("close", ...)`
        let mut whole = member;
        while matches!(
            tree.kind(tree.parent(whole)),
            "parenthesized_expression" | "as_expression" | "non_null_expression"
        ) {
            whole = tree.parent(whole);
        }
        let call = tree.parent(whole);
        let is_called = tree.is(call, "call_expression") && tree.field(whole) == "function";
        if !is_called {
            // `typeof client.from === "function"`, `!client.rpc`: only a look whether it is there.
            let is_a_look = tree.is(call, "unary_expression")
                && ["typeof", "!"]
                    .iter()
                    .any(|sign| tree.text(call).starts_with(sign));
            if !is_a_look && self.client(object).is_some() {
                found
                    .queries_not_read
                    .push(self.not_read(member, reasons::TAKEN_OUT));
            }
            return;
        }
        let arguments = self.module.arguments(call);
        let Some(first) = arguments.first() else {
            return;
        };
        let Some(client) = self.client(object) else {
            if self.is_like_one(method, object, call, *first) {
                let why = self.not_there(object);
                let why = why.unwrap_or_else(|| reasons::CLIENT.to_string());
                found.queries_not_read.push(self.not_read(*first, &why));
            }
            return;
        };
        let asked = Asked {
            method,
            call,
            first: *first,
            second: arguments.get(1).copied(),
            client: &client,
        };
        // `const table = (name) => supabase.from(name)`: each call names its own table and goes on
        // with its own columns.
        let callers = self.callers_with_tables(&asked);
        if callers.is_empty() {
            let chain = chain(self.program, self.here(call));
            let names = self.names(*first, client.schema.as_deref());
            self.asks(&asked, &chain, names, found);
        }
        for one in callers {
            let chain = chain::from_one(self.program, self.here(call), one.call);
            self.asks(&asked, &chain, vec![one.table], found);
        }
    }

    /// The calls of the function around a query that name its table and get the query back. Empty
    /// when they all name the same one, or when one of them is not shown.
    fn callers_with_tables(&self, asked: &Asked<'_>) -> Vec<OfCaller> {
        let Value::Param(file, param) = self.program.value(self.here(asked.first)) else {
            return Vec::new();
        };
        let start = self.here(asked.call);
        if asked.method != "from" || file != self.file || !param.path.is_empty() {
            return Vec::new();
        }
        let function = At {
            file,
            node: param.function,
        };
        let callers = Callers::of(self.program, function);
        let is_known = callers.not_followed.is_empty() && callers.known.len() > 1;
        if !is_known || !chain::is_given_back(self.program, start, function) {
            return Vec::new();
        }
        let schema = asked.client.schema.as_deref();
        let of = |call: At| {
            let module = self.program.module(call.file)?;
            let node = *module.arguments(call.node).get(param.index)?;
            let table = client::text(self.program, At { node, ..call });
            let table = match (table, schema) {
                (Some(name), Some(schema)) if !name.is_empty() => {
                    Shown::Shown(Name::new(schema, name))
                }
                _ => return None,
            };
            Some(OfCaller { call, table })
        };
        let all: Option<Vec<OfCaller>> = callers.known.into_iter().map(of).collect();
        all.unwrap_or_default()
    }

    /// One query, with every table that it may ask.
    fn asks(
        &self,
        asked: &Asked<'_>,
        chain: &Chain<'s>,
        names: Vec<Shown<Name>>,
        found: &mut RepoDatabase,
    ) {
        let tree = &self.module.tree;
        let (method, first, client) = (asked.method, &asked.first, asked.client);
        let place = Place {
            path: self.program.path(self.file).to_string(),
            line: tree.line(*first) as usize,
            end_line: chain.last as usize,
        };
        // Which columns a query of another project asks for says nothing about these files.
        if let Some(why) = self.addresses.elsewhere(self.program, client, self.file) {
            let table = Shown::NotShown { not_shown: why };
            let named = names.iter().filter_map(|name| name.get().cloned());
            let nothing = Fields {
                names: Vec::new(),
                all: true,
            };
            let asks = if method == "from" {
                Asks::Table {
                    table,
                    reads: nothing.clone(),
                    writes: nothing,
                    adds_rows: false,
                    rows_may_hold_more: false,
                    related: Vec::new(),
                }
            } else {
                Asks::Function {
                    function: table,
                    arguments: nothing,
                    rows: None,
                }
            };
            found.queries.push(Query {
                sql: None,
                conflict: Vec::new(),
                sometimes: Vec::new(),
                in_some: Vec::new(),
                total: None,
                perhaps: None,
                instead_of: named.collect(),
                database: None,
                place,
                does: chain.does(method),
                asks,
                one_of: Vec::new(),
                all_columns: false,
                open: Vec::new(),
            });
            return;
        }
        let mut open: Vec<String> = chain.open.iter().cloned().collect();
        let database = match self.addresses.project(self.program, client, &place.path) {
            Project::Only => None,
            Project::In(folder) => Some(folder),
            Project::NotShown => {
                open.push(reasons::PROJECT.to_string());
                None
            }
        };
        let first_at = self.here(*first);
        let mut names = names;
        if let Some(only) = column::limited_to(self.traced, first_at).filter(|_| method == "from") {
            // `if (table === "shops") await db.from(table)`
            let is_open = names.iter().any(|name| name.get().is_none());
            let schema = client.schema.as_deref();
            match (is_open, schema) {
                (true, Some(schema)) => {
                    let all = only
                        .into_iter()
                        .map(|name| Shown::Shown(Name::new(schema, name)));
                    names = all.collect();
                }
                _ => {
                    let is_kept = |name: &Shown<Name>| {
                        name.get().is_none_or(|name| only.contains(&name.name))
                    };
                    if names.iter().any(is_kept) {
                        names.retain(is_kept);
                    }
                }
            }
        }
        let is_one = names.len() == 1;
        let is_chosen = !is_one
            && (column::is_chosen(self.traced, first_at)
                || column::is_looked_at(self.traced, first_at));
        let shown = |name: &Shown<Name>| match name {
            Shown::Shown(name) => Some(name.clone()),
            Shown::NotShown { .. } => None,
        };
        let all: Vec<Name> = names
            .iter()
            .filter(|_| is_chosen)
            .filter_map(shown)
            .collect();
        for name in names {
            let own = shown(&name);
            let read = if method == "from" {
                self.table(name, is_one, chain)
            } else {
                self.function(name, is_one, asked.second, chain)
            };
            let mut open = open.clone();
            open.extend(read.open.map(str::to_string));
            open.extend(read.under);
            found.queries.push(Query {
                sql: None,
                conflict: read.conflict,
                sometimes: read.sometimes,
                in_some: read.in_some,
                total: read.total,
                perhaps: self.addresses.perhaps(client),
                instead_of: all
                    .iter()
                    .filter(|n| Some(*n) != own.as_ref())
                    .cloned()
                    .collect(),
                database: database.clone(),
                place: place.clone(),
                does: chain.does(method),
                asks: read.asks,
                one_of: Vec::new(),
                all_columns: read.all_columns,
                open,
            });
        }
    }

    fn client(&self, object: NodeId) -> Option<Client> {
        let object = self.module.bare(object);
        let tree = &self.module.tree;
        let name = tree.is(object, "identifier").then(|| tree.text(object));
        let key = name.and_then(|name| self.module.key_of(name, object));
        let look = || client::client(self.traced, self.here(object));
        let Some(key) = key else {
            return look();
        };
        if let Some(known) = self.clients.borrow().get(&key) {
            return known.clone();
        }
        let found = look();
        self.clients.borrow_mut().insert(key, found.clone());
        found
    }

    /// The file that the client comes from, when the repo does not hold it.
    fn not_there(&self, object: NodeId) -> Option<String> {
        let mut value = self.program.value(self.here(object));
        if let Value::Code(made) = value {
            if self.program.kind(made) == "call_expression" {
                let function = self
                    .program
                    .module(made.file)?
                    .tree
                    .child(made.node, "function")?;
                value = self.program.value(At {
                    node: function,
                    ..made
                });
            }
        }
        let Value::Outside(outside) = value else {
            return None;
        };
        let specifier = outside.specifier;
        let is_a_file = ["./", "../", "@/", "~/", "$lib/"];
        let is_a_file = is_a_file.iter().any(|start| specifier.starts_with(start));
        is_a_file.then(|| format!("{}`{specifier}`", super::NO_FILE))
    }

    fn not_read(&self, at: NodeId, reason: &str) -> NotRead {
        let tree = &self.module.tree;
        NotRead {
            more: 0,
            place: Place {
                path: self.program.path(self.file).to_string(),
                line: tree.line(at) as usize,
                end_line: tree.end_line(at) as usize,
            },
            reason: reason.to_string(),
            hides: Hides::Nothing,
        }
    }

    /// Whether a call on something that is not traced looks like one on a client.
    fn is_like_one(&self, method: &str, object: NodeId, call: NodeId, first: NodeId) -> bool {
        let object = self.here(object);
        let goes_on = || other_places::starts_like_one(self.program, self.here(call));
        if method == "rpc" {
            // `this.rpc("fs.read", ...)` calls something else: no function has such a name.
            let written = self.module.tree.text(first);
            let is_no_name =
                self.module.tree.is(first, "string") && written.contains(['.', '/', ':']);
            return self.signs.any
                && !is_no_name
                && !self.is_own_object(object)
                && !other_places::is_of_another_builder(self.program, object);
        }
        // In a repository that says nothing of Supabase the client may come from a package of the
        // company.
        let may_be = self.signs.any
            || (self.module.tree.is(first, "string")
                && other_places::is_of_a_package(self.program, object));
        may_be
            && goes_on()
            && !self.is_own_object(object)
            && !other_places::is_of_another_builder(self.program, object)
    }

    /// `this.rpc(...)` in a class of the app, which is no client.
    fn is_own_object(&self, object: At) -> bool {
        let tree = &self.module.tree;
        let node = self.module.bare(object.node);
        let mut at = node;
        tree.is(node, "this")
            && loop {
                if is_class(tree.kind(at)) {
                    break !tree.children(at).any(|c| tree.is(c, "class_heritage"));
                }
                let parent = tree.parent(at);
                if parent == at {
                    break false;
                }
                at = parent;
            }
    }

    /// `supabase.storage.from("avatars")` names a bucket for files.
    fn is_storage(&self, object: NodeId) -> bool {
        let tree = &self.module.tree;
        let mut object = self.module.bare(object);
        if tree.is(object, "identifier") {
            let name = tree.text(object);
            if let Some(crate::client_server::syntax::module::Binding::Value(value)) =
                self.module.binding(name, object)
            {
                object = self.module.bare(*value);
            }
        }
        tree.is(object, "member_expression")
            && tree.child(object, "property").map(|p| tree.text(p)) == Some("storage")
    }

    /// Every name the argument may be.
    fn names(&self, at: NodeId, schema: Option<&str>) -> Vec<Shown<Name>> {
        let not_shown = |why: &str| Shown::NotShown {
            not_shown: why.to_string(),
        };
        let read = Texts::new(self.program).read(self.here(at));
        let mut texts: Vec<Option<String>> = read.iter().map(|text| plain(text)).collect();
        // `clear("orders")`, `(table: "orders" | "lines") => ...`, `for (const table of TABLES)`
        if texts.len() == 1 && texts[0].is_none() {
            texts = column::texts(self.traced, self.here(at), true);
        }
        texts
            .into_iter()
            .map(|text| match (text, schema) {
                (Some(name), Some(schema)) if !name.is_empty() => {
                    Shown::Shown(Name::new(schema, name))
                }
                (Some(_), None) => not_shown(reasons::SCHEMA),
                _ => not_shown(reasons::BUILT),
            })
            .collect()
    }

    /// The table and its columns. When a condition decides on both, nobody knows which column
    /// belongs to which table, so only the table is told.
    fn table(&self, table: Shown<Name>, is_one: bool, chain: &Chain<'s>) -> Read {
        let mut reading = Reading::default();
        let mut varies = false;
        let is_known = |link: &&Link<'s>| {
            let is_mixed = link.is_later && (!is_one || chain.is_one_of_several);
            !(is_mixed && link.may_name_a_column())
        };
        let links: Vec<&Link<'s>> = chain.links.iter().filter(is_known).collect();
        let is_mixed = links.len() < chain.links.len();
        // What the query selects first: a filter may name a table by the alias it gets there.
        let is_sure = |link: &&&Link<'s>| link.under.is_none();
        for link in links
            .iter()
            .filter(is_sure)
            .filter(|l| l.method == "select")
        {
            let first = link.arguments.first();
            let first = first.and_then(|at| match link.argument(self.program, *at) {
                Argument::At(at) => Some(at),
                Argument::LeftOut => None,
            });
            let texts = first.map(|at| {
                let is_own = chain.starts_beside(self.program, at);
                column::texts(self.traced, at, is_own)
            });
            let texts = texts.unwrap_or_else(|| vec![Some("*".to_string())]);
            varies |= texts.len() > 1;
            reading.select(texts);
        }
        for link in links.iter().filter(is_sure) {
            varies |= self.link(link, (&table, chain), &mut reading);
        }
        let mut under = Vec::new();
        for link in &links {
            let Some(why) = &link.under else { continue };
            let mut own = Reading::default();
            self.link(link, (&table, chain), &mut own);
            // `if (state) query = query.eq("state", state)`: a name that this table may not have.
            if link.method == "select" || !reading.takes(own) {
                under.push(why.clone());
            }
        }
        if varies && !is_one {
            reading = Reading::default();
        }
        let all_columns = reading.asks_for_every();
        let adds_rows = reading.makes_rows();
        let rows_may_hold_more = reading.holds_more();
        let conflict = reading.conflict_columns();
        let sometimes = reading.only_sometimes();
        let in_some = reading.not_in_each();
        let total = reading.total();
        let (reads, writes, related) = reading.into_parts();
        Read {
            asks: Asks::Table {
                table,
                reads,
                writes,
                adds_rows,
                rows_may_hold_more,
                related,
            },
            all_columns,
            conflict,
            sometimes,
            in_some,
            total,
            under,
            open: (is_mixed || (varies && !is_one)).then_some(reasons::MIXED),
        }
    }

    /// Whether a condition decides on the names it writes or matches.
    fn link(
        &self,
        link: &Link<'s>,
        (table, chain): (&Shown<Name>, &Chain<'s>),
        reading: &mut Reading,
    ) -> bool {
        let mut varies = false;
        let first = match link.arguments.first() {
            Some(at) => match link.argument(self.program, *at) {
                Argument::At(at) => Some(at),
                // `if (by) query.order(by)` in a helper that this query did not give one.
                Argument::LeftOut => return false,
            },
            None => None,
        };
        // Every column that the argument may name.
        let mut columns = |at: At, of: Option<String>, reading: &mut Reading| {
            let is_own = chain.starts_beside(self.program, at);
            let texts = column::texts(self.traced, at, is_own);
            varies |= texts.len() > 1;
            for text in texts {
                reading.filter(text, of.clone());
            }
        };
        match (link.method, first) {
            ("insert" | "update" | "upsert", Some(at)) => {
                let is_own = chain.starts_beside(self.program, at);
                let row = rows::names(self.traced, at, is_own);
                varies = row.varies;
                // The compiler checks a type of the live database, but only against its own table.
                let is_checked = |of: &String| table.get().is_some_and(|t| t.name == *of);
                // `const rows = []`, filled in a way that was not seen: no row has no name at all.
                let is_empty = row.names.is_empty() && row.of.is_empty();
                let all = row.all && !is_empty && row.of.iter().all(is_checked);
                let sometimes = row.sometimes.intersection(&row.names).cloned();
                reading.sometimes(sometimes);
                if link.method != "update" {
                    reading.in_some(row.in_some());
                }
                reading.write(row.names, all);
                if link.method != "update" && row.of.is_empty() {
                    reading.adds_rows();
                }
                if row.by_type {
                    reading.may_hold_more();
                }
                let options = link.arguments.get(1).copied();
                match options.map(|at| self.option(at, "onConflict")) {
                    None | Some(Found::No) => {}
                    Some(Found::Text(columns)) => {
                        reading.conflict(&columns);
                        let columns = columns.split(',').map(|c| Some(c.trim().to_string()));
                        columns.for_each(|c| reading.filter(c, None));
                    }
                    Some(Found::NotShown) => reading.filter(None, None),
                }
            }
            ("match", Some(at)) => {
                let row = rows::names(self.traced, at, true);
                varies = row.varies;
                for name in row.names {
                    reading.filter(Some(name), None);
                }
                if !row.all || !row.of.is_empty() {
                    reading.filter(None, None);
                }
            }
            ("or", Some(at)) => {
                let options = link.arguments.get(1).copied();
                let of = |key| options.map_or(Found::No, |at| self.option(at, key));
                let of = match (of("referencedTable"), of("foreignTable")) {
                    (Found::No, Found::No) => None,
                    (Found::Text(table), _) | (Found::No, Found::Text(table)) => Some(table),
                    _ => {
                        reading.filter(None, None);
                        return varies;
                    }
                };
                let texts = match column::each_joined(self.program, at) {
                    Some(each) => Texts::new(self.program).read(each),
                    None => Texts::new(self.program).read(at),
                };
                varies |= texts.len() > 1;
                let names = texts.iter().flat_map(|text| filter::columns(text));
                names.for_each(|name| reading.filter(name, of.clone()));
            }
            ("order", Some(at)) => {
                let options = link.arguments.get(1).copied();
                let of = |key| options.map_or(Found::No, |at| self.option(at, key));
                match (of("referencedTable"), of("foreignTable")) {
                    (Found::No, Found::No) => columns(at, None, reading),
                    (Found::Text(table), _) | (Found::No, Found::Text(table)) => {
                        columns(at, Some(table), reading);
                    }
                    _ => reading.filter(None, None),
                }
            }
            (method, Some(at)) if query::takes_a_column(method) => columns(at, None, reading),
            _ => {}
        }
        varies
    }

    fn option(&self, options: At, key: &'s str) -> Found {
        use crate::client_server::syntax::Value;
        match self.program.member_of(self.program.value(options), key) {
            Value::Absent => Found::No,
            Value::Code(at) => client::text(self.program, at).map_or(Found::NotShown, Found::Text),
            _ => Found::NotShown,
        }
    }

    fn function(
        &self,
        function: Shown<Name>,
        is_one: bool,
        arguments: Option<NodeId>,
        chain: &Chain<'s>,
    ) -> Read {
        let given = arguments.filter(|at| !self.module.tree.is(*at, "undefined"));
        let given = given.map(|at| rows::names(self.traced, self.here(at), true));
        let mut open = None;
        let mut sometimes = Vec::new();
        let arguments = match given {
            None => Fields {
                names: Vec::new(),
                all: true,
            },
            Some(row) if row.varies && !is_one => {
                open = Some(reasons::MIXED);
                Fields {
                    names: Vec::new(),
                    all: false,
                }
            }
            Some(row) => {
                // An argument that a condition gives may be missing as well as there.
                if row.varies {
                    let always = arguments.map(|at| rows::written(self.program, self.here(at)));
                    let always = always.unwrap_or_default();
                    let names = row.names.iter().filter(|name| !always.contains(*name));
                    sometimes = names.cloned().collect();
                }
                Fields {
                    names: row.names.into_iter().collect(),
                    all: row.all && !row.by_type,
                }
            }
        };
        let mut under: Vec<String> = (chain.links.iter())
            .filter_map(|link| link.under.clone())
            .collect();
        let mut rows = None;
        if chain.links.iter().any(Link::names_columns) {
            let of = self.table(function.clone(), is_one, chain);
            open = open.or(of.open);
            sometimes.extend(of.sometimes);
            under = of.under;
            if let Asks::Table { reads, related, .. } = of.asks {
                rows = Some(OfRows { reads, related });
            }
        }
        Read {
            asks: Asks::Function {
                function,
                arguments,
                rows,
            },
            all_columns: false,
            conflict: Vec::new(),
            sometimes,
            in_some: Vec::new(),
            total: None,
            under,
            open,
        }
    }
}

/// What one query asks for.
struct Read {
    asks: Asks,
    all_columns: bool,
    /// The columns of `onConflict`.
    conflict: Vec<String>,
    sometimes: Vec<String>,
    in_some: Vec<InSome>,
    total: Option<String>,
    /// Calls that a condition in a helper decides on and whose names are not all shown.
    under: Vec<String>,
    /// Why more names may be asked for.
    open: Option<&'static str>,
}

/// The value of an option.
enum Found {
    No,
    Text(String),
    NotShown,
}
