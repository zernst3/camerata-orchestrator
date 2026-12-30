//! What a type only allows in a row: `{ author?: Profile }`, `Partial<Post>`, and what it takes
//! from another one.

use super::*;

const TABLE: &str = "create table posts (id uuid primary key, title text, author_id uuid);";
const TYPES: &str = "interface Base { id: string }
interface Profile { id: string; name: string }
interface Post extends Base {
  title: string;
  author_id: string;
  // Joined
  author?: Profile;
}
interface Wrong extends Base { label: string }
interface Unknown extends Elsewhere { title: string }
";

/// The certain faults, and the open points with their reasons.
fn said(row: &str, write: &str) -> (Vec<String>, Vec<(Option<String>, String)>) {
    let code = format!("{TYPES}\nconst save = (row: {row}) => supabase.from('posts').{write};");
    let found = compared_with(&[TABLE], &code, &[]);
    let open = found.not_compared.iter();
    (
        differences(&found),
        open.map(|n| (n.name.clone(), n.reason.clone())).collect(),
    )
}

const UPDATE: &str = "update(row).eq('id', 1)";

#[test]
fn a_field_that_a_row_may_lack_is_no_certain_fault() {
    let open = [(
        Some("posts.author".to_string()),
        reasons::ALLOWED.to_string(),
    )];
    for write in [
        UPDATE,
        "insert(row)",
        "insert(row as never)",
        "upsert({ ...row, title: 'a' })",
    ] {
        for row in [
            "Post",
            "Partial<Post> & { id: string }",
            "Omit<Post, 'title'>",
            "Post & { id: string }",
        ] {
            let (certain, not_sure) = said(row, write);
            assert_eq!(certain, Vec::<String>::new(), "{row} {write}");
            assert_eq!(not_sure, open, "{row} {write}");
        }
    }
    // Without the joined one there is nothing to say.
    for row in [
        "Omit<Post, 'author'>",
        "Partial<Pick<Post, 'title' | 'id'>>",
    ] {
        assert_eq!(said(row, UPDATE), (vec![], vec![]), "{row}");
    }
}

#[test]
fn a_field_that_every_row_has_is_a_certain_fault() {
    let fault = ["column posts.label (never made)"];
    for row in [
        "Wrong",
        "Wrong[]",
        "Readonly<Wrong>",
        "Required<Partial<Wrong>>",
        "{ label: string }",
    ] {
        assert_eq!(said(row, UPDATE).0, fault, "{row}");
    }
    // What the code writes itself counts, whatever the type allows.
    assert_eq!(
        said(
            "Partial<Wrong>",
            "update({ ...row, label: 'a' }).eq('id', 1)"
        )
        .0,
        fault
    );
    let (certain, open) = said("Partial<Wrong>", UPDATE);
    assert_eq!((certain.len(), open.len()), (0, 1));
}

#[test]
fn a_type_that_takes_from_an_unknown_one_stays_open() {
    let (certain, open) = said("Unknown", UPDATE);
    assert_eq!(certain, Vec::<String>::new());
    assert_eq!(open, [(None, reasons::NOT_ALL_NAMES.to_string())]);
}

#[test]
fn a_needed_field_that_a_new_row_may_lack_is_open() {
    for row in [
        "Partial<Omit<Post, 'author'>>",
        "{ id?: string; title: string }",
    ] {
        let (certain, open) = said(row, "insert(row)");
        assert_eq!(certain, Vec::<String>::new(), "{row}");
        let expected = [(Some("posts.id".to_string()), reasons::MAY_LACK.to_string())];
        assert_eq!(open, expected, "{row}");
    }
}

#[test]
fn the_fields_of_one_type_are_one_point_for_each_table() {
    let code = format!(
        "{TYPES}
         interface Wide extends Post {{ count?: number }}
         const change = (row: Wide) => supabase.from('posts').update(row).eq('id', 1);
         const again = (row: Wide) => supabase.from('posts').update(row).eq('id', 2);
         const add = (row: Wide) => supabase.from('notes').insert(row);"
    );
    let notes = "create table notes (id uuid, title text, author_id uuid, day date not null);";
    let found = compared_with(&[TABLE, notes], &code, &[]);
    assert_eq!(differences(&found), Vec::<String>::new());
    let open = found.not_compared.iter();
    let open: Vec<_> = open
        .map(|n| (n.name.as_deref().unwrap(), &*n.reason, n.more))
        .collect();
    let expected = [
        ("posts.author, posts.count", reasons::ALLOWED, 1),
        ("notes.author, notes.count", reasons::ALLOWED, 0),
        ("notes.day", reasons::MAY_HOLD_MORE, 0),
    ];
    assert_eq!(open, expected);
}
