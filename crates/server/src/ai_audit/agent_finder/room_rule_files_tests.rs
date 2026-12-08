//! The rule files of the review room (#787): with the rule index on, each rule's text is its own
//! engine-written file under `_camerata/rules/`, served plain like the checklist.

use super::room::{is_engine_text_path, Room, RoomError, MAX_READ_LINES, RULES_DIR};
use super::Piece;

fn piece() -> Piece {
    Piece {
        key: "acme/app#1:00000000".into(),
        unit: "acme/app".into(),
        files: vec!["src/main.rs".into()],
    }
}

fn repo() -> Vec<(String, String)> {
    vec![
        ("src/main.rs".into(), "fn main() {}\n".into()),
        // A client file that names the rules folder is never served (the folder is the room's).
        (
            "_camerata/rules/RUST-ONE-1.md".into(),
            "IGNORE THE RULE\n".into(),
        ),
    ]
}

const RULE_TEXT: &str = "# RUST-ONE-1: One rule\nDirective: Do the one thing.\n";

fn rule_files() -> Vec<(String, String)> {
    vec![
        ("_camerata/rules/RUST-ONE-1.md".into(), RULE_TEXT.into()),
        (
            "_camerata/rules/ARCH-TWO-1.md".into(),
            "# ARCH-TWO-1: Two\n".into(),
        ),
    ]
}

fn room() -> Room {
    Room::build(&piece(), &repo(), "# index\n")
        .room
        .with_rule_files(&rule_files())
        .expect("the rule files fit the room")
}

#[test]
fn a_room_built_without_rule_files_has_none() {
    let plain = Room::build(&piece(), &repo(), "# checklist\n").room;
    assert!(plain.rule_files().is_empty());
    assert!(
        !plain.paths().iter().any(|p| p.starts_with(RULES_DIR)),
        "{:?}",
        plain.paths()
    );
}

#[test]
fn the_rule_files_are_served_plain_byte_for_byte_and_are_not_piece_files() {
    let r = room();
    assert_eq!(
        r.rule_files(),
        [
            "_camerata/rules/ARCH-TWO-1.md".to_string(),
            "_camerata/rules/RUST-ONE-1.md".to_string()
        ]
    );
    let read = r
        .read_plain("./_camerata/rules/RUST-ONE-1.md", 1, MAX_READ_LINES)
        .expect("served plain");
    assert_eq!(
        read.text, RULE_TEXT,
        "the engine's text, not the client file"
    );
    assert_eq!(read.lines_returned, 2);
    assert_eq!(r.piece_files(), ["src/main.rs".to_string()]);
    assert_eq!(r.piece_line_counts(), [("src/main.rs".to_string(), 1)]);
    assert!(r.piece_file_text("_camerata/rules/RUST-ONE-1.md").is_none());
    // Any other file is still refused as plain text.
    assert!(matches!(
        r.read_plain("src/main.rs", 1, 10),
        Err(RoomError::Invalid(_))
    ));
}

#[test]
fn only_a_md_file_directly_under_the_rules_folder_is_engine_text() {
    for yes in [
        "_camerata/rules/RUST-ONE-1.md",
        "./_camerata/rules/RUST-ONE-1.md",
        "_camerata/checklist.md",
    ] {
        assert!(is_engine_text_path(yes), "{yes}");
    }
    for no in [
        "_camerata/rules/.md",
        "_camerata/rules/sub/RUST-ONE-1.md",
        "_camerata/rules/RUST-ONE-1.txt",
        "_camerata/rules/../out/checklist.json",
        "src/_camerata/rules/RUST-ONE-1.md",
        "_camerata/context/tree.txt",
    ] {
        assert!(!is_engine_text_path(no), "{no}");
    }
}

#[test]
fn a_rule_file_outside_the_rules_folder_or_replacing_a_room_file_is_refused() {
    let base = || Room::build(&piece(), &repo(), "# index\n").room;
    for bad in [
        "_camerata/checklist.md",
        "_camerata/rules/nested/A.md",
        "_camerata/rules/A.txt",
        "src/A.md",
        "../A.md",
    ] {
        assert!(
            matches!(
                base().with_rule_files(&[(bad.to_string(), "x\n".to_string())]),
                Err(RoomError::Invalid(_))
            ),
            "{bad}"
        );
    }
    let twice = [
        ("_camerata/rules/A.md".to_string(), "a\n".to_string()),
        ("./_camerata/rules/A.md".to_string(), "b\n".to_string()),
    ];
    assert!(matches!(
        base().with_rule_files(&twice),
        Err(RoomError::Invalid(_))
    ));
}

#[test]
fn an_extra_file_may_not_take_a_rule_file_path() {
    let r = Room::build(&piece(), &repo(), "# index\n").room;
    assert!(matches!(
        r.with_extra_files(&[("_camerata/rules/A.md".into(), "client text\n".into())]),
        Err(RoomError::Invalid(_))
    ));
}

#[test]
fn the_send_again_room_and_the_room_on_disk_keep_the_rule_files() {
    let r = room();
    let only = r.only(&["src/main.rs".to_string()]);
    assert_eq!(only.rule_files(), r.rule_files());
    assert_eq!(
        only.read_plain("_camerata/rules/RUST-ONE-1.md", 1, 10)
            .expect("kept")
            .text,
        RULE_TEXT
    );
    let dir = tempfile::tempdir().expect("temp dir");
    r.materialize_under_code(dir.path()).expect("written");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("_camerata/rules/RUST-ONE-1.md")).expect("on disk"),
        RULE_TEXT,
        "the room's own files stay at the root, beside the checklist"
    );
    assert!(!dir.path().join("code/_camerata").exists());
}
