//! `channel.on("postgres_changes", { schema: "public", table: "orders", filter: "id=eq.7" }, f)`:
//! a listener on the changes of a table. It names the table and the column of its filter.

use std::collections::BTreeSet;

use camerata_api_types::app_database::{
    Asks, Does, Fields, Name, Place, Query, RepoDatabase, Shown, DEFAULT_SCHEMA,
};

use super::client::text;
use super::{column, reasons, Asking, Found};
use crate::client_server::syntax::module::Binding;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::Value;
use crate::client_server::text::{Piece, Reader as Texts};

/// What a listener listens to.
struct Heard {
    /// `None` when it listens to every table.
    tables: Option<Vec<Option<String>>>,
    schema: Found,
    /// The columns of the filter. `None` when it has none.
    columns: Option<Vec<Option<String>>>,
}

impl<'s> Asking<'_, 's> {
    /// The listeners of the file, and the lines that are read by this.
    pub(super) fn listeners(&self, found: &mut RepoDatabase) -> Vec<(String, usize)> {
        let tree = &self.module.tree;
        let mut read = Vec::new();
        let mut said: BTreeSet<Vec<&str>> = BTreeSet::new();
        for member in self.module.members_called("on") {
            let call = tree.parent(*member);
            if !tree.is(call, "call_expression") || tree.field(*member) != "function" {
                continue;
            }
            let arguments = self.module.arguments(call);
            let [event, options, ..] = arguments[..] else {
                continue;
            };
            let is_it = text(self.program, self.here(event));
            let options = self.module.bare(options);
            if is_it.as_deref() != Some("postgres_changes") || !tree.is(options, "object") {
                continue;
            }
            let path = self.program.path(self.file).to_string();
            read.push((path.clone(), tree.line(event) as usize));
            // One listener for each event on the same table asks for the same.
            let asked = ["schema", "table", "filter"].map(|key| self.written(options, key));
            if !said.insert(asked.to_vec()) {
                continue;
            }
            let object = tree.child(*member, "object");
            let client = object.and_then(|o| self.client_of_a_channel(o));
            let elsewhere = client.map(|c| self.addresses.elsewhere(self.program, &c, self.file));
            let place = Place {
                path,
                line: tree.line(event) as usize,
                end_line: tree.end_line(options) as usize,
            };
            match elsewhere {
                None => {
                    let why = self.not_read(event, reasons::CLIENT);
                    found.queries_not_read.push(why);
                }
                Some(Some(why)) => found.queries_not_read.push(self.not_read(event, &why)),
                Some(None) => {
                    let heard = self.heard(options);
                    found.queries.extend(queries(heard, &place));
                }
            }
        }
        read
    }

    /// What stands behind a key of an object, as it is written.
    fn written(&self, object: NodeId, key: &str) -> &'s str {
        let tree = &self.module.tree;
        let mut members = tree.children(object);
        let value = members.find_map(|m| match tree.kind(m) {
            "pair" if tree.child(m, "key").map(|k| tree.text(k)) == Some(key) => {
                tree.child(m, "value")
            }
            "shorthand_property_identifier" if tree.text(m) == key => Some(m),
            _ => None,
        });
        value.map_or("", |v| tree.text(v))
    }

    fn heard(&self, options: NodeId) -> Heard {
        let program = self.program;
        let of = |key| program.member_of(program.value(self.here(options)), key);
        let tables = match of("table") {
            Value::Absent => None,
            Value::Code(at) => Some(column::texts(self.traced, at, true)),
            _ => Some(self.of_callers(options, "table")),
        };
        let columns = match of("filter") {
            Value::Absent => None,
            Value::Code(at) => {
                let texts = Texts::new(program).read(at);
                Some(texts.iter().map(|text| filtered(text)).collect())
            }
            _ => Some(vec![None]),
        };
        let is_all = |t: &Vec<Option<String>>| t.iter().all(|t| t.as_deref() == Some("*"));
        Heard {
            tables: tables.filter(|t| !is_all(t)),
            schema: self.option(self.here(options), "schema"),
            columns,
        }
    }

    /// `{ table }`, where the name is a parameter that the callers give.
    fn of_callers(&self, options: NodeId, key: &str) -> Vec<Option<String>> {
        let tree = &self.module.tree;
        let mut members = tree.children(options);
        let value = members.find_map(|m| match tree.kind(m) {
            "pair" if tree.child(m, "key").map(|k| tree.text(k)) == Some(key) => {
                tree.child(m, "value")
            }
            "shorthand_property_identifier" if tree.text(m) == key => Some(m),
            _ => None,
        });
        value.map_or_else(
            || vec![None],
            |at| column::texts(self.traced, self.here(at), true),
        )
    }

    /// The client of `supabase.channel("a").on(...)`, also when the channel has a name.
    fn client_of_a_channel(&self, object: NodeId) -> Option<super::Client> {
        let tree = &self.module.tree;
        let mut at = self.module.bare(object);
        for _ in 0..100 {
            at = self.module.bare(match tree.kind(at) {
                "call_expression" => tree.child(at, "function")?,
                "member_expression" => {
                    let object = tree.child(at, "object")?;
                    if tree.child(at, "property").map(|p| tree.text(p)) == Some("channel") {
                        return self.client(object);
                    }
                    object
                }
                "identifier" => match self.module.binding(tree.text(at), at) {
                    Some(Binding::Value(value)) => *value,
                    _ => return None,
                },
                _ => return None,
            });
        }
        None
    }
}

/// `orders` and `id` of `{ table: "orders", filter: "id=eq.7" }`, for each table that it may be.
fn queries(heard: Heard, place: &Place) -> Vec<Query> {
    let schema = match heard.schema {
        Found::No => DEFAULT_SCHEMA.to_string(),
        Found::Text(schema) => schema,
        Found::NotShown => String::new(),
    };
    let Some(tables) = heard.tables.filter(|_| schema != "*") else {
        return Vec::new();
    };
    let is_one = tables.len() == 1;
    let columns = heard.columns.unwrap_or_default();
    let is_mixed = !is_one && !columns.is_empty();
    let names: BTreeSet<String> = columns.iter().flatten().cloned().collect();
    let reads = Fields {
        all: is_mixed || columns.iter().all(Option::is_some),
        names: match is_mixed {
            true => Vec::new(),
            false => names.into_iter().collect(),
        },
    };
    let query = |table: Option<String>| Query {
        sql: None,
        conflict: Vec::new(),
        sometimes: Vec::new(),
        in_some: Vec::new(),
        total: None,
        perhaps: None,
        instead_of: Vec::new(),
        database: None,
        place: place.clone(),
        does: vec![Does::Read],
        asks: Asks::Table {
            table: match table {
                Some(_) if schema.is_empty() => Shown::NotShown {
                    not_shown: reasons::SCHEMA.to_string(),
                },
                Some(table) => Shown::Shown(Name::new(schema.as_str(), &table)),
                None => Shown::NotShown {
                    not_shown: reasons::BUILT.to_string(),
                },
            },
            reads: reads.clone(),
            writes: Fields {
                names: Vec::new(),
                all: true,
            },
            adds_rows: false,
            rows_may_hold_more: false,
            related: Vec::new(),
        },
        one_of: Vec::new(),
        all_columns: false,
        open: match is_mixed {
            true => vec![reasons::MIXED.to_string()],
            false => Vec::new(),
        },
    };
    tables.into_iter().map(query).collect()
}

/// `id` of `id=eq.7`. The value may be put in while the app runs, the name may not.
fn filtered(pieces: &[Piece<'_>]) -> Option<String> {
    let Some(Piece::Text(first)) = pieces.first() else {
        return None;
    };
    let (column, _) = first.split_once('=')?;
    Some(column.trim().to_string())
}
