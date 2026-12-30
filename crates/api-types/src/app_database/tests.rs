use super::*;

fn place() -> Place {
    Place {
        path: "a.sql".to_string(),
        line: 1,
        end_line: 2,
    }
}

#[test]
fn a_name_says_its_schema_only_when_it_is_not_the_usual_one() {
    assert_eq!(Name::public("orders").to_string(), "orders");
    assert_eq!(Name::new("billing", "orders").to_string(), "billing.orders");
}

#[test]
fn a_repository_comes_back_as_it_was_saved() {
    let mut repo = RepoDatabase::default();
    let id = || "id".to_string();
    repo.schemas.push(Schema {
        database: "db".to_string(),
        tables: vec![Table {
            name: Name::public("orders"),
            place: place(),
            made: true,
            columns: vec![Column {
                name: id(),
                place: place(),
                required: true,
                default: false,
                may_be_filled: None,
                may_be_required: false,
                unique: true,
                unique_may_be_gone: false,
            }],
            foreign_keys: vec![ForeignKey {
                name: None,
                columns: vec![id()],
                to: Name::public("customers"),
                may_be_gone: false,
            }],
            keys_removed: Vec::new(),
            unique: Vec::new(),
            not_whole: None,
        }],
        views: vec![View {
            name: Name::public("open"),
            place: place(),
            rows: None,
        }],
        functions: vec![Function {
            only_type: None,
            gives: None,
            name: Name::public("close"),
            place: place(),
            arguments: vec![Argument {
                name: None,
                optional: true,
            }],
            takes_any: true,
        }],
        removed: vec![Removed {
            of: Name::public("orders"),
            column: Some(id()),
            renamed_to: None,
            made_again: false,
            place: place(),
        }],
        may_be_gone: vec![Removed {
            of: Name::public("orders"),
            column: None,
            renamed_to: Some("sales".to_string()),
            made_again: false,
            place: place(),
        }],
        not_read: vec![
            NotRead {
                more: 0,
                place: place(),
                reason: "a block".to_string(),
                hides: Hides::Names(vec![id()]),
            },
            NotRead {
                more: 0,
                place: place(),
                reason: "a block".to_string(),
                hides: Hides::Everything,
            },
        ],
    });
    let nothing = || Fields {
        names: Vec::new(),
        all: true,
    };
    repo.queries = vec![
        Query {
            database: None,
            place: place(),
            does: vec![Does::Insert, Does::Upsert],
            one_of: Vec::new(),
            all_columns: false,
            open: Vec::new(),
            in_some: Vec::new(),
            perhaps: None,
            sql: None,
            conflict: Vec::new(),
            sometimes: Vec::new(),
            total: None,
            instead_of: Vec::new(),
            asks: Asks::Table {
                table: Shown::Shown(Name::public("orders")),
                reads: nothing(),
                writes: nothing(),
                adds_rows: false,
                rows_may_hold_more: false,
                related: vec![Related {
                    through: None,
                    name: "customers".to_string(),
                    reads: nothing(),
                    related: Vec::new(),
                }],
            },
        },
        Query {
            database: Some("db".to_string()),
            place: place(),
            does: Vec::new(),
            one_of: Vec::new(),
            all_columns: false,
            open: Vec::new(),
            in_some: Vec::new(),
            perhaps: None,
            sql: None,
            conflict: Vec::new(),
            sometimes: Vec::new(),
            total: None,
            instead_of: Vec::new(),
            asks: Asks::Function {
                function: Shown::NotShown {
                    not_shown: "built".to_string(),
                },
                arguments: nothing(),
                rows: None,
            },
        },
    ];
    repo.claims.push(Claim {
        table: Name::public("orders"),
        column: id(),
        says: Claimed::ForeignKey(Name::public("customers")),
        model: "prisma".to_string(),
        place: place(),
    });
    let saved = AppDatabase {
        repos: BTreeMap::from([("shop".to_string(), Saved::Read(repo))]),
        comparison: None,
    };
    let text = serde_json::to_string(&saved).expect("it can be saved");
    let back: AppDatabase = serde_json::from_str(&text).expect("it can be read");
    assert_eq!(back, saved);
}
