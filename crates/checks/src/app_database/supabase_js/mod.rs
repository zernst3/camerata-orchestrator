//! The queries of supabase-js: `.from("orders").select("id, customers(name)").eq("id", id)` and
//! `.rpc("close_order", { order_id: id })`.
//!
//! Only a call on a client counts that comes from a package of Supabase ([`client`]). One that
//! looks like it and is not traced to it is said ([`NotRead`]).

mod chain;
mod client;
mod query;
mod rows;
mod select;

#[cfg(test)]
mod tests;

use camerata_api_types::app_database::{
    Asks, Fields, Hides, Name, NotRead, Place, Query, RepoDatabase, Shown,
};

use self::chain::{links, Link};
use self::query::Reading;
use super::Reader;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program};
use crate::client_server::text::{plain, Reader as Texts};
use crate::model_calls::skipped;

pub(super) struct SupabaseJs;

/// The reasons a query or a part of it is not shown.
mod reasons {
    pub(super) const BUILT: &str = "the name is put together while the app runs";
    pub(super) const SCHEMA: &str = "the code does not show the schema it asks";
    pub(super) const CLIENT: &str = "its client was not traced to a package of Supabase";
    pub(super) const FILE: &str = "queries in this file type are not read";
}

/// What a query on a table does first.
const STARTS: &[&str] = &["select", "insert", "update", "upsert", "delete"];

impl Reader for SupabaseJs {
    fn read(&self, files: &[(String, String)]) -> RepoDatabase {
        let mut found = RepoDatabase::default();
        let (program, unread) = Program::read(files, |path| !skipped(path));
        let uses_supabase = program
            .files()
            .any(|(_, m)| m.specifiers().iter().any(|s| client::is_supabase(s)));
        if !uses_supabase {
            return found;
        }
        for (path, reason) in unread {
            found.queries_not_read.push(whole_file(&path, reason));
        }
        for (path, text) in files {
            let is_component = [".vue", ".svelte", ".astro"]
                .iter()
                .any(|e| path.ends_with(e));
            let asks = text.contains(".from(") || text.contains(".rpc(");
            if is_component && asks && !skipped(path) {
                found.queries_not_read.push(whole_file(path, reasons::FILE));
            }
        }
        for (file, module) in program.files() {
            let asks = Asking {
                program: &program,
                module,
                file,
            };
            asks.read(&mut found);
        }
        found
    }
}

fn whole_file(path: &str, reason: &str) -> NotRead {
    NotRead {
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
    module: &'p Module<'s>,
    file: FileId,
}

impl<'s> Asking<'_, 's> {
    fn here(&self, node: NodeId) -> At {
        At {
            file: self.file,
            node,
        }
    }

    fn read(&self, found: &mut RepoDatabase) {
        let tree = &self.module.tree;
        for method in ["from", "rpc"] {
            for member in self.module.members_called(method) {
                let call = tree.parent(*member);
                let is_called =
                    tree.is(call, "call_expression") && tree.field(*member) == "function";
                let arguments = self.module.arguments(call);
                let (true, Some(object), Some(first)) =
                    (is_called, tree.child(*member, "object"), arguments.first())
                else {
                    continue;
                };
                if self.is_storage(object) {
                    continue;
                }
                let (links, last) = links(self.module, call);
                let place = Place {
                    path: self.program.path(self.file).to_string(),
                    line: tree.line(*first) as usize,
                    end_line: last as usize,
                };
                let Some(client) = client::client(self.program, self.here(object)) else {
                    let is_like_one = tree.is(*first, "string")
                        && (method == "rpc"
                            || links.first().is_some_and(|l| STARTS.contains(&l.method)));
                    if is_like_one {
                        found.queries_not_read.push(NotRead {
                            place,
                            reason: reasons::CLIENT.to_string(),
                            hides: Hides::Nothing,
                        });
                    }
                    continue;
                };
                for name in self.names(*first, client.schema.as_deref()) {
                    let asks = if method == "from" {
                        self.table(name, &links)
                    } else {
                        self.function(name, arguments.get(1).copied())
                    };
                    found.queries.push(Query {
                        database: None,
                        place: place.clone(),
                        asks,
                    });
                }
            }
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
        let texts = Texts::new(self.program).read(self.here(at));
        texts
            .iter()
            .map(|text| match (plain(text), schema) {
                (Some(name), Some(schema)) if !name.is_empty() => {
                    Shown::Shown(Name::new(schema, name))
                }
                (Some(_), None) => not_shown(reasons::SCHEMA),
                _ => not_shown(reasons::BUILT),
            })
            .collect()
    }

    fn table(&self, table: Shown<Name>, links: &[Link<'s>]) -> Asks {
        let mut reading = Reading::default();
        // What the query selects first: a filter may name a table by the alias it gets there.
        for link in links.iter().filter(|l| l.method == "select") {
            let texts = link.arguments.first().map(|at| {
                let texts = Texts::new(self.program).read(self.here(*at));
                texts.iter().map(|t| plain(t)).collect()
            });
            reading.select(texts.unwrap_or_else(|| vec![Some("*".to_string())]));
        }
        for link in links {
            self.link(link, &mut reading);
        }
        let (reads, writes, related) = reading.into_parts();
        Asks::Table {
            table,
            reads,
            writes,
            related,
        }
    }

    fn link(&self, link: &Link<'s>, reading: &mut Reading) {
        let first = link.arguments.first().map(|at| self.here(*at));
        let text = |at: At| client::text(self.program, at);
        match (link.method, first) {
            ("insert" | "update" | "upsert", Some(at)) => {
                let (names, all) = rows::names(self.program, at);
                reading.write(names, all);
                let options = link.arguments.get(1).map(|at| self.here(*at));
                match options.map(|at| self.option(at, "onConflict")) {
                    None | Some(Found::No) => {}
                    Some(Found::Text(columns)) => {
                        let columns = columns.split(',').map(|c| Some(c.trim().to_string()));
                        columns.for_each(|c| reading.filter(c, None));
                    }
                    Some(Found::NotShown) => reading.filter(None, None),
                }
            }
            ("match", Some(at)) => {
                let (names, all) = rows::names(self.program, at);
                for name in names {
                    reading.filter(Some(name), None);
                }
                if !all {
                    reading.filter(None, None);
                }
            }
            ("or", Some(_)) => reading.filter(None, None),
            ("order", Some(at)) => {
                let options = link.arguments.get(1).map(|at| self.here(*at));
                let of = |key| options.map_or(Found::No, |at| self.option(at, key));
                match (of("referencedTable"), of("foreignTable")) {
                    (Found::No, Found::No) => reading.filter(text(at), None),
                    (Found::Text(table), _) | (Found::No, Found::Text(table)) => {
                        reading.filter(text(at), Some(table));
                    }
                    _ => reading.filter(None, None),
                }
            }
            (method, Some(at)) if query::takes_a_column(method) => reading.filter(text(at), None),
            _ => {}
        }
    }

    fn option(&self, options: At, key: &'s str) -> Found {
        use crate::client_server::syntax::Value;
        match self.program.member_of(self.program.value(options), key) {
            Value::Absent => Found::No,
            Value::Code(at) => client::text(self.program, at).map_or(Found::NotShown, Found::Text),
            _ => Found::NotShown,
        }
    }

    fn function(&self, function: Shown<Name>, arguments: Option<NodeId>) -> Asks {
        let (names, all) = match arguments {
            None => (Vec::new(), true),
            Some(at) if self.module.tree.is(at, "undefined") => (Vec::new(), true),
            Some(at) => {
                let (names, all) = rows::names(self.program, self.here(at));
                (names.into_iter().collect(), all)
            }
        };
        Asks::Function {
            function,
            arguments: Fields { names, all },
        }
    }
}

/// The value of an option.
enum Found {
    No,
    Text(String),
    NotShown,
}
