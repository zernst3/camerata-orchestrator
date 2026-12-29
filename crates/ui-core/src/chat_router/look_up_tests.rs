//! The look-up markers, what the model is told and the places an answer names.

use super::*;
use camerata_api_types::chat_look_up::{CodeAccess, LookUp, LookedUp, Place, OPEN_MAX_LINES};

fn find(name: &str) -> LookUp {
    LookUp::Find {
        name: name.to_string(),
    }
}

fn open(path: &str, from: usize, to: usize) -> LookUp {
    LookUp::Open {
        path: path.to_string(),
        from,
        to,
    }
}

fn place(path: &str, from: usize, to: usize) -> Place {
    Place {
        path: path.to_string(),
        from,
        to,
    }
}

fn code() -> CodeAccess {
    CodeAccess {
        mark: "0123456789abcdef0123456789abcdef".to_string(),
        commit: "c".repeat(40),
        shown: Some(place("src/job.rs", 10, 90)),
        refused: None,
    }
}

#[test]
fn markers_are_read_in_order_and_each_once() {
    let answer = "[[find: send_mail]]\nand [[open: src/a b.rs 10-60]] [[find: send_mail]]\n\
                  [[open: src/c.rs 7]]\n[[open: src/d.rs]]\n[[find:Größe::x]]";
    assert_eq!(
        parse_look_ups(answer),
        [
            find("send_mail"),
            open("src/a b.rs", 10, 60),
            open("src/c.rs", 7, 6 + OPEN_MAX_LINES),
            open("src/d.rs", 1, OPEN_MAX_LINES),
            find("Größe::x"),
        ]
    );
    assert_eq!(
        parse_look_ups("[[open: a.rs 5-9999]]"),
        [open("a.rs", 5, 4 + OPEN_MAX_LINES)],
        "a longer piece is cut"
    );
}

#[test]
fn a_marker_that_is_not_written_as_told_asks_for_nothing() {
    for bad in [
        "",
        "plain text",
        "[[find: ]]",
        "[[find: a\nb]]",
        "[[find: open",
        "[[open: ]]",
        "[[open: a.rs 9-3]]",
        "[[open: a.rs 0-3]]",
        "[[open: a.rs 3-x]]",
        "[[open: a.rs 99999999999999999999999]]",
        "[[fetch: user-guide]]",
        "[find: a]",
    ] {
        assert_eq!(parse_look_ups(bad), [], "{bad:?}");
    }
    // One broken marker does not hide the next.
    assert_eq!(parse_look_ups("[[find: a\n[[find: b]]"), [find("b")]);
}

/// The server refuses these; here they stay what the model wrote.
#[test]
fn a_path_is_handed_on_as_it_was_written() {
    for path in ["../x", "/etc/hosts", "src/é.rs"] {
        let asked = parse_look_ups(&format!("[[open: {path} 1-2]]"));
        assert_eq!(asked, [open(path, 1, 2)]);
    }
}

#[test]
fn an_answer_is_shown_without_its_markers() {
    assert_eq!(
        strip_look_ups("A [[find: x]]B [[open: y 1-2]]\n[[open: z 9-1]]C [[find: d"),
        "A B \nC [[find: d"
    );
}

#[test]
fn the_guide_is_there_only_when_something_can_be_looked_up() {
    let guide = look_up_guide(&code());
    for said in [
        "[[find: name]]",
        "[[open: path/to/file 10-60]]",
        "at most 4",
        "2 rounds",
    ] {
        assert!(guide.contains(said), "{said}: {guide}");
    }
    assert!(!guide.contains(&code().mark) && !guide.contains(&code().commit));
    let shut = CodeAccess {
        refused: Some("The commit is gone.".to_string()),
        ..code()
    };
    let guide = look_up_guide(&shut);
    assert!(guide.contains("The commit is gone.") && !guide.contains("[["));
    assert_eq!(look_up_guide(&CodeAccess::default()), "");
}

#[test]
fn the_note_says_what_is_left_and_when_to_stop() {
    assert_eq!(look_up_note(0, 0, false), "");
    let first = look_up_note(2, 0, false);
    assert!(first.contains("2 of 4") && !first.contains("Answer now"));
    let last = look_up_note(4, 3, true);
    assert!(last.contains("3 more that you asked for did not run"));
    assert!(last.contains("Answer now") && last.contains("what would settle it"));
}

#[test]
fn a_place_counts_as_shown_only_when_every_line_of_it_was() {
    let looked_up = [LookedUp {
        look_up: find("x"),
        refused: None,
        places: vec![place("src/x.rs", 4, 4), place("src/x.rs", 5, 5)],
        more: false,
        text: String::new(),
    }];
    let answer = "At `src/job.rs:12` and (src/x.rs:4-5), again src/job.rs:12. But src/x.rs:6, \
                  src/job.rs:80-95 and src/none.rs:1! See https://example.com:443, 10:30, \
                  crate::db:3 and note:5.";
    let named: Vec<(String, bool)> = named_places(answer, &code(), &looked_up)
        .into_iter()
        .map(|n| {
            (
                format!("{}:{}-{}", n.place.path, n.place.from, n.place.to),
                n.shown,
            )
        })
        .collect();
    let want = [
        ("src/job.rs:12-12", true),
        ("src/x.rs:4-5", true),
        ("src/x.rs:6-6", false),
        ("src/job.rs:80-95", false),
        ("src/none.rs:1-1", false),
    ];
    assert_eq!(named, want.map(|(p, s)| (p.to_string(), s)));
}
