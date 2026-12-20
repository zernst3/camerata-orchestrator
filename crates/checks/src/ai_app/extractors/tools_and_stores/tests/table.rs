//! The store table's own shape: every row is reachable and has no duplicate names.

use std::collections::BTreeSet;

use super::super::store_table::{all_libs, StoreLib};

fn method_names(lib: &StoreLib) -> Vec<&'static str> {
    let m = &lib.methods;
    m.read
        .iter()
        .chain(m.write)
        .chain(m.neutral)
        .chain(m.narrow)
        .chain(m.retriever)
        .copied()
        .collect()
}

#[test]
fn no_store_method_is_listed_twice_in_one_row() {
    for lib in all_libs() {
        let names = method_names(lib);
        let unique: BTreeSet<_> = names.iter().collect();
        assert_eq!(names.len(), unique.len(), "{:?}: {names:?}", lib.modules);
        let mut client: Vec<&str> = lib.openers.iter().map(|o| o.method).collect();
        client.extend(lib.client_ops.iter().map(|o| o.method));
        client.extend(lib.client_neutral.iter().copied());
        let unique: BTreeSet<_> = client.iter().collect();
        assert_eq!(client.len(), unique.len(), "{:?}: {client:?}", lib.modules);
    }
}

#[test]
fn every_row_makes_something() {
    for lib in all_libs() {
        assert!(!lib.modules.is_empty());
        assert!(
            !lib.clients.is_empty() || !lib.classes.is_empty(),
            "{:?} makes no client and no store",
            lib.modules
        );
    }
}
