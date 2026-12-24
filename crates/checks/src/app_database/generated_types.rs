//! The names in the TypeScript types that the Supabase command line writes from the live database:
//! `public: { Tables: { orders: { Row: { id: string } } }, Functions: { close: { Args: {...} } } }`.

use camerata_api_types::app_database::{LiveName, Name, RepoDatabase};

use super::Reader;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{plain_key, Program};

pub(super) struct GeneratedTypes;

impl Reader for GeneratedTypes {
    fn read(&self, files: &[(String, String)]) -> RepoDatabase {
        let is_one = |text: &str| {
            ["Tables:", "Functions:", "Row:"]
                .iter()
                .all(|w| text.contains(w))
        };
        let chosen: Vec<(String, String)> = files
            .iter()
            .filter(|(_, text)| is_one(text))
            .cloned()
            .collect();
        let (program, _) = Program::read(&chosen, |path| !path.contains("node_modules/"));
        let mut in_types = Vec::new();
        for (_, module) in program.files() {
            let tree = &module.tree;
            for node in members(tree, tree.root()) {
                match key(tree, node) {
                    "Tables" | "Views" => named(tree, node, "Row", &mut in_types),
                    "Functions" => named(tree, node, "Args", &mut in_types),
                    _ => {}
                }
            }
        }
        in_types.sort();
        in_types.dedup();
        RepoDatabase {
            in_types,
            ..RepoDatabase::default()
        }
    }
}

/// Every member of a type below `node`, however deep.
fn members<'t>(tree: &'t Syntax<'_>, node: NodeId) -> impl Iterator<Item = NodeId> + 't {
    let below = tree.subtree(node).skip(1);
    below.filter(|n| tree.is(*n, "property_signature"))
}

/// The members that stand in no other member of `node`.
fn own<'t>(tree: &'t Syntax<'_>, node: NodeId) -> impl Iterator<Item = NodeId> + 't {
    members(tree, node).filter(move |n| above(tree, *n) == Some(node))
}

/// The member that `node` stands in.
fn above(tree: &Syntax<'_>, node: NodeId) -> Option<NodeId> {
    let mut at = node;
    loop {
        let parent = tree.parent(at);
        if parent == at {
            return None;
        }
        if tree.is(parent, "property_signature") {
            return Some(parent);
        }
        at = parent;
    }
}

fn key<'s>(tree: &Syntax<'s>, member: NodeId) -> &'s str {
    let name = tree.child(member, "name");
    name.map_or("", |n| plain_key(tree.text(n)))
}

/// Each table or function of the group, with the names in its `part`.
fn named(tree: &Syntax<'_>, group: NodeId, part: &str, found: &mut Vec<LiveName>) {
    let Some(schema) = above(tree, group).map(|s| key(tree, s)) else {
        return;
    };
    for one in own(tree, group) {
        let of = Name::new(schema, key(tree, one));
        let parts = own(tree, one).filter(|p| key(tree, *p) == part);
        for name in parts.flat_map(|p| own(tree, p)) {
            found.push(LiveName {
                of: of.clone(),
                part: Some(key(tree, name).to_string()),
            });
        }
        found.push(LiveName { of, part: None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPES: &str = r#"
export type Database = {
  public: {
    Tables: {
      orders: {
        Row: { id: string; due_on: string | null; meta: { tier: string } };
        Insert: { id?: string; only_here?: string };
        Relationships: [{ foreignKeyName: "a"; columns: ["id"] }];
      };
    };
    Views: { [_ in never]: never };
    Functions: {
      close_order: { Args: { order_id: string; "Note": string }; Returns: undefined };
      total: { Args: { a: number } | { b: number }; Returns: number };
      now_there: { Args: never; Returns: string };
    };
  };
  billing: { Tables: { invoices: { Row: { no: number } } }; Functions: { [_ in never]: never } };
};
"#;

    #[test]
    fn tables_functions_and_their_parts_with_their_schema() {
        let files = vec![("src/database.types.ts".to_string(), TYPES.to_string())];
        let found = GeneratedTypes.read(&files).in_types;
        let said: Vec<String> = found
            .iter()
            .map(|n| match &n.part {
                Some(part) => format!("{}({part})", n.of),
                None => n.of.to_string(),
            })
            .collect();
        assert_eq!(
            said,
            [
                "billing.invoices",
                "billing.invoices(no)",
                "close_order",
                "close_order(Note)",
                "close_order(order_id)",
                "now_there",
                "orders",
                "orders(due_on)",
                "orders(id)",
                "orders(meta)",
                "total",
                "total(a)",
                "total(b)",
            ]
        );
    }

    #[test]
    fn a_type_of_the_app_with_rows_is_no_such_file() {
        let own = "type Grid = { Tables: { a: { Row: { x: number } } } };";
        let files = vec![("src/grid.ts".to_string(), own.to_string())];
        assert!(GeneratedTypes.read(&files).in_types.is_empty());
    }
}
