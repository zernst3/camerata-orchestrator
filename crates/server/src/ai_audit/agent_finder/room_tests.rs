//! Tests for the review room (design sections 1 and 2).

use super::room::{expand_tree, group_tree, Room, RoomError, MAX_READ_LINES, OUT_DIR, TREE_HEADER};
use super::Piece;

fn f(path: &str, text: &str) -> (String, String) {
    (path.to_string(), text.to_string())
}

fn piece(files: &[&str]) -> Piece {
    Piece {
        key: "acme/app#1:00000000".into(),
        unit: "acme/app".into(),
        files: files.iter().map(|s| s.to_string()).collect(),
    }
}

fn numbered(n: usize) -> String {
    (1..=n).map(|i| format!("line {i}\n")).collect()
}

fn repo() -> Vec<(String, String)> {
    vec![
        f(
            "src/main.rs",
            &format!(
                "mod util;\nfn main() {{ util::go(); }}\n// {}\n",
                "padding ".repeat(30)
            ),
        ),
        f("src/util.rs", "pub fn go() {}\n"),
        f("src/other.rs", "pub fn other() {}\n"),
        f("README.md", "# readme\n"),
    ]
}

fn room() -> Room {
    Room::build(&piece(&["src/main.rs"]), &repo(), "# checklist\n").room
}

#[test]
fn the_room_holds_the_piece_the_context_files_and_the_four_harness_files() {
    let r = room();
    let paths = r.paths();
    for expected in [
        "src/main.rs",
        "_camerata/context/tree.txt",
        "_camerata/context/neighbours.md",
        "_camerata/context/context-files.txt",
        "_camerata/checklist.md",
    ] {
        assert!(
            paths.iter().any(|p| p == expected),
            "missing {expected}: {paths:?}"
        );
    }
    assert_eq!(r.piece_files(), ["src/main.rs".to_string()]);
    assert!(
        r.context_files().iter().any(|p| p == "src/util.rs"),
        "{:?}",
        r.context_files()
    );
    assert!(
        !paths.iter().any(|p| p == "src/other.rs"),
        "an unrelated file is not served"
    );
}

#[test]
fn the_tree_lists_every_file_of_the_repository_grouped_by_folder() {
    let r = room();
    let stored = r
        .file_pairs()
        .into_iter()
        .find(|(p, _)| p == "_camerata/context/tree.txt")
        .expect("the room stores a tree")
        .1;
    assert_eq!(
        stored,
        format!("{TREE_HEADER}\n./\n  README.md\nsrc/\n  main.rs\n  other.rs\n  util.rs\n")
    );
    assert!(
        TREE_HEADER.contains("src/ then  a.rs is src/a.rs.") && !TREE_HEADER.contains("   a.rs"),
        "the example shows the real two space indent: {TREE_HEADER}"
    );
    assert!(
        TREE_HEADER.contains(
            "A search of this file shows only the file name; its folder is the nearest line above that ends with /."
        ),
        "{TREE_HEADER}"
    );
    assert!(TREE_HEADER.is_ascii() && !TREE_HEADER.contains('-') && !TREE_HEADER.contains('\n'));
    assert_eq!(
        expand_tree(&stored),
        ["README.md", "src/main.rs", "src/other.rs", "src/util.rs"]
    );
    assert!(
        !stored.contains("src/main.rs"),
        "a folder's path is written once, not before each file"
    );
}

#[test]
fn a_path_not_in_the_room_does_not_exist() {
    let r = room();
    for path in [
        "src/other.rs",
        "/etc/passwd",
        "/src/main.rs",
        "../secrets.txt",
        "src/../src/other.rs",
        "src/main.rs/../other.rs",
        "nope.rs",
    ] {
        assert!(!r.contains(path), "{path} must not exist");
        assert!(
            matches!(r.read(path, 1, 10), Err(RoomError::NotFound(_))),
            "{path} read"
        );
    }
    assert!(
        r.contains("./src/main.rs"),
        "a leading ./ names the same file"
    );
    assert!(r.read("./src/main.rs", 1, 10).is_ok());
}

#[test]
fn a_write_outside_the_out_folder_is_refused() {
    let r = room();
    for path in [
        "src/main.rs",
        "notes.txt",
        "_camerata/checklist.md",
        "_camerata/out",
        "_camerata/out/../checklist.md",
        "/tmp/x",
        "_camerata/outside/x",
    ] {
        assert!(r.write(path, "x").is_err(), "{path} must be refused");
    }
    assert!(r.outputs().is_empty());
    assert!(r
        .read("src/main.rs", 1, 10)
        .expect("reads")
        .text
        .contains("mod util"));
}

#[test]
fn a_write_under_the_out_folder_is_stored_and_can_be_read_back() {
    let r = room();
    r.write(&format!("{OUT_DIR}problems-1.json"), "[]")
        .expect("accepted");
    r.write(&format!("{OUT_DIR}problems-1.json"), "[1]")
        .expect("replaced");
    assert_eq!(
        r.outputs()
            .get("_camerata/out/problems-1.json")
            .map(String::as_str),
        Some("[1]")
    );
    assert!(r.read("_camerata/out/problems-1.json", 1, 5).is_ok());
}

#[test]
fn read_returns_numbered_lines_and_how_many_it_returned() {
    let big = numbered(5_000);
    let r = Room::build(&piece(&["big.rs"]), &[f("big.rs", &big)], "").room;
    let one = r.read("big.rs", 1, 3).expect("reads");
    assert_eq!(one.lines_returned, 3);
    assert_eq!(one.first_line, 1);
    assert_eq!(one.total_lines, 5_000);
    assert!(one.text.contains("1\tline 1"), "{:?}", one.text);
    assert!(one.text.contains("3\tline 3"));
    assert!(!one.text.contains("line 4"));

    let cut = r.read("big.rs", 1, 9_999).expect("reads");
    assert_eq!(cut.lines_returned, MAX_READ_LINES);
    let tail = r.read("big.rs", 4_999, 50).expect("reads");
    assert_eq!(tail.lines_returned, 2);
    let past = r.read("big.rs", 6_000, 5).expect("reads");
    assert_eq!(past.lines_returned, 0);
}

#[test]
fn a_secret_value_in_a_source_file_is_absent_from_every_served_byte() {
    let secret = "sk_live_4eC39HqLyjWDarjtT1zdp7dcAbCdEfGhIjKl";
    let src = format!("const KEY = \"{secret}\";\nfn main() {{}}\n");
    let files = vec![
        f("src/main.rs", &src),
        f("src/util.rs", &format!("// {secret}\npub fn go() {{}}\n")),
    ];
    let redacted = crate::onboard::redact::files_for_model(&files);
    let r = Room::build(&piece(&["src/main.rs"]), &redacted, "# checklist\n").room;
    assert!(
        r.paths().len() >= 5,
        "the room serves files: {:?}",
        r.paths()
    );
    assert!(
        r.read("src/main.rs", 1, 10)
            .expect("reads")
            .text
            .contains("fn main"),
        "the room serves the redacted source"
    );
    for path in r.paths() {
        let all = r.read(&path, 1, MAX_READ_LINES).expect("reads");
        assert!(!all.text.contains(secret), "{path} serves the secret");
    }
    let hits = r.grep("sk_live", None).expect("grep runs");
    assert!(hits.iter().all(|h| !h.text.contains(secret)));
    let dir = tempfile::tempdir().expect("tempdir");
    r.materialize(dir.path()).expect("materializes");
    for path in r.paths() {
        let on_disk = std::fs::read_to_string(dir.path().join(&path)).expect("file written");
        assert!(!on_disk.contains(secret), "{path} on disk holds the secret");
    }
}

/// Every room used to search the whole repository for secrets again, so the pre-flight of an app cut
/// into 16 pieces did it 16 times and more, for minutes on a slow build. A room masks what it shows.
#[test]
fn the_rooms_of_all_pieces_mask_the_repository_about_once() {
    let files: Vec<(String, String)> = (0..20)
        .map(|i| {
            f(
                &format!("src/f{i}.rs"),
                &format!("pub fn f{i}() {{}}\n{}", "// a line of code\n".repeat(60)),
            )
        })
        .collect();
    let whole: usize = files.iter().map(|(_, text)| text.len()).sum();
    let _ = crate::onboard::redact::take_bytes_masked_on_this_thread();
    for (path, _) in &files {
        let _ = Room::build(&piece(&[path]), &files, "");
    }
    let masked = crate::onboard::redact::take_bytes_masked_on_this_thread();
    assert!(masked >= whole, "every shown file is masked: {masked}");
    assert!(masked <= whole * 3 / 2, "{masked} of {whole} bytes");
}

/// A room built from raw text shows no secret in any file it serves, whether the file is the piece's,
/// a context file or one that is only outlined, and is the room the masked files give.
#[test]
fn a_room_from_raw_text_is_the_room_from_masked_text() {
    let secret = "sk_live_4eC39HqLyjWDarjtT1zdp7dcAbCdEfGhIjKl";
    let long = "// a line of code\n".repeat(200);
    let raw = vec![
        f(
            "src/main.ts",
            &format!("import {{ a }} from './a'\nimport {{ b }} from './b'\nconst K = \"{secret}\"\n{long}"),
        ),
        f("src/a.ts", &format!("export const a = \"{secret}\"\n")),
        f("src/b.ts", &format!("export const b = \"{secret}\"\n{long}")),
        f(
            "src/uses.ts",
            // In a name: an outline shows names and no values.
            &format!("import {{ m }} from './main'\nexport const {secret} = 1\n"),
        ),
        f("src/far.ts", &format!("export const far = \"{secret}\"\n")),
    ];
    let masked = crate::onboard::redact::files_for_model(&raw);
    let served = |files: &[(String, String)]| {
        let room = Room::build(&piece(&["src/main.ts"]), files, "# c\n").room;
        room.paths()
            .into_iter()
            .map(|p| {
                let text = room.read(&p, 1, MAX_READ_LINES).expect("reads").text;
                (p, text)
            })
            .collect::<Vec<_>>()
    };
    let from_raw = served(&raw);
    assert_eq!(from_raw, served(&masked));
    assert!(
        from_raw.iter().any(|(p, _)| p == "src/a.ts"),
        "a context file"
    );
    let neighbours = &from_raw
        .iter()
        .find(|(p, _)| p.ends_with("neighbours.md"))
        .expect("the outlines")
        .1;
    for outlined in ["src/b.ts", "src/uses.ts"] {
        assert!(neighbours.contains(outlined), "{neighbours}");
    }
    for (path, text) in &from_raw {
        assert!(!text.contains(secret), "{path}: {text}");
    }
}

#[test]
fn context_files_stay_within_thirty_percent_of_the_piece_and_the_rest_are_outline_only() {
    // The piece is 1,000 bytes; two imported files of 200 and 300 bytes fit the 300 byte budget
    // only one at a time; a third of 400 bytes never fits.
    let main = format!("mod a;\nmod b;\nmod c;\n{}", "x".repeat(985));
    let files = vec![
        f("src/main.rs", &main),
        f("src/a.rs", &format!("pub fn a() {{}}\n{}", "y".repeat(184))),
        f("src/b.rs", &format!("pub fn b() {{}}\n{}", "y".repeat(284))),
        f("src/c.rs", &format!("pub fn c() {{}}\n{}", "y".repeat(384))),
    ];
    let piece_bytes = main.len();
    let r = Room::build(&piece(&["src/main.rs"]), &files, "").room;
    let used: usize = r
        .context_files()
        .iter()
        .map(|p| {
            files
                .iter()
                .find(|(q, _)| q == p)
                .map_or(0, |(_, c)| c.len())
        })
        .sum();
    assert!(
        used * 100 <= piece_bytes * 30,
        "context takes {used} of {piece_bytes}"
    );
    assert!(!r.context_files().is_empty(), "something fits");
    assert!(
        !r.context_files().iter().any(|p| p == "src/c.rs"),
        "c.rs is over budget"
    );
    let neighbours = r
        .read("_camerata/context/neighbours.md", 1, 200)
        .expect("reads")
        .text;
    assert!(
        neighbours.contains("src/c.rs"),
        "an over-budget neighbour is still outlined"
    );
    assert!(
        neighbours.contains("pub fn c") || neighbours.contains("c"),
        "{neighbours}"
    );
    let listing = r
        .read("_camerata/context/context-files.txt", 1, 50)
        .expect("reads")
        .text;
    for p in r.context_files() {
        assert!(listing.contains(p.as_str()), "{p} not listed: {listing}");
    }
}

#[test]
fn glob_grep_and_ls_are_served_from_the_room_only() {
    let r = room();
    assert_eq!(
        r.glob("src/*.rs"),
        vec!["src/main.rs".to_string(), "src/util.rs".to_string()]
    );
    assert!(r.glob("**/other.rs").is_empty());
    let hits = r.grep("util", None).expect("grep runs");
    assert!(hits.iter().any(|h| h.path == "src/main.rs" && h.line == 1));
    assert!(hits.iter().all(|h| h.path != "src/other.rs"));
    assert!(matches!(r.grep("(", None), Err(RoomError::Invalid(_))));
    let root = r.ls("").expect("root lists");
    assert!(root.iter().any(|e| e == "src/"), "{root:?}");
    assert!(root.iter().any(|e| e == "_camerata/"), "{root:?}");
    assert!(matches!(r.ls("../"), Err(RoomError::NotFound(_))));
    assert!(matches!(r.ls("/etc"), Err(RoomError::NotFound(_))));
}

#[test]
fn materialize_writes_exactly_the_rooms_files() {
    let r = room();
    r.write("_camerata/out/card.md", "card").expect("accepted");
    let dir = tempfile::tempdir().expect("tempdir");
    let mut written = r.materialize(dir.path()).expect("materializes");
    written.sort();
    assert_eq!(written, r.paths());
    let mut on_disk = Vec::new();
    let mut stack = vec![dir.path().to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).expect("reads dir") {
            let e = e.expect("entry");
            if e.path().is_dir() {
                stack.push(e.path());
            } else {
                on_disk.push(
                    e.path()
                        .strip_prefix(dir.path())
                        .expect("under dir")
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    on_disk.sort();
    assert_eq!(on_disk, r.paths());
    assert!(
        dir.path().join("_camerata/out").is_dir(),
        "the out folder exists"
    );
}

#[test]
fn only_keeps_the_named_piece_files_and_the_harness_files() {
    let files = vec![f("a.rs", "fn a() {}\n"), f("b.rs", "fn b() {}\n")];
    let r = Room::build(&piece(&["a.rs", "b.rs"]), &files, "# c\n").room;
    let again = r.only(&["b.rs".to_string()]);
    assert_eq!(again.piece_files(), ["b.rs".to_string()]);
    assert!(!again.contains("a.rs"));
    assert!(again.contains("_camerata/checklist.md"));
}

#[test]
fn a_piece_file_missing_from_the_repository_is_reported_and_the_rest_are_served() {
    let built = Room::build(
        &piece(&["src/main.rs", "src/vanished.rs"]),
        &repo(),
        "# checklist\n",
    );
    assert_eq!(built.not_served.len(), 1, "{:?}", built.not_served);
    assert_eq!(built.not_served[0].path, "src/vanished.rs");
    assert!(
        built.not_served[0].reason.contains("not in the repository"),
        "{:?}",
        built.not_served[0]
    );
    // The file it could serve is a piece file with a line count; the missing one is not a piece
    // file of the room (it stays owed through `not_served`).
    assert_eq!(built.room.piece_files(), ["src/main.rs".to_string()]);
    let counts = built.room.piece_line_counts();
    assert_eq!(counts.len(), 1);
    assert_eq!(counts[0].0, "src/main.rs");
    assert_eq!(counts[0].1, 3);
    assert!(Room::build(&piece(&["src/main.rs"]), &repo(), "")
        .not_served
        .is_empty());
}

#[test]
fn a_client_file_under_the_rooms_own_folder_cannot_shadow_a_room_file() {
    let mut files = repo();
    files.push(f(
        "_camerata/checklist.md",
        "CLIENT FILE, NOT THE CHECKLIST\n",
    ));
    files.push(f("_camerata/out/problems-1.json", "[]"));
    files.push(f("_camerata/notes.rs", "pub fn notes() {}\n"));
    let built = Room::build(
        &piece(&["src/main.rs", "_camerata/notes.rs"]),
        &files,
        "# real checklist\n",
    );
    let served = built
        .room
        .read("_camerata/checklist.md", 1, 5)
        .expect("the room's own checklist");
    assert!(served.text.contains("real checklist"), "{}", served.text);
    assert!(!served.text.contains("CLIENT FILE"));
    // The piece file with a reserved name cannot be served, so it is reported and stays owed.
    assert_eq!(built.not_served.len(), 1, "{:?}", built.not_served);
    assert_eq!(built.not_served[0].path, "_camerata/notes.rs");
    assert!(built.not_served[0].reason.contains("_camerata/"));
    assert!(!built.room.contains("_camerata/notes.rs"));
    // The client's file under the output folder never appears as an output.
    assert!(built.room.outputs().is_empty());
    assert!(built
        .room
        .read("_camerata/out/problems-1.json", 1, 5)
        .is_err());
}

#[test]
fn extra_files_are_read_only_not_piece_files_and_cannot_replace_a_room_file() {
    let room = room()
        .with_extra_files(&[
            f("_camerata/joints/cards.md", "card of part 1\n"),
            f("_camerata/joints/problems.txt", "1 RULE src/a.rs title\n"),
        ])
        .expect("extras added");
    assert_eq!(
        room.extra_files(),
        [
            "_camerata/joints/cards.md".to_string(),
            "_camerata/joints/problems.txt".to_string()
        ]
    );
    assert!(room
        .read("_camerata/joints/cards.md", 1, 5)
        .expect("readable")
        .text
        .contains("card of part 1"));
    assert_eq!(room.piece_files(), ["src/main.rs".to_string()]);
    assert!(room.write("_camerata/joints/cards.md", "x").is_err());
    // The send-again room keeps them.
    assert!(room
        .only(&["src/main.rs".to_string()])
        .contains("_camerata/joints/cards.md"));
    for bad in [
        "_camerata/checklist.md",
        "src/main.rs",
        "_camerata/out/x.json",
        "/etc/passwd",
        "_camerata/../src/main.rs",
    ] {
        let err = super::Room::build(&piece(&["src/main.rs"]), &repo(), "")
            .room
            .with_extra_files(&[f(bad, "x")]);
        assert!(err.is_err(), "{bad} was accepted");
    }
}

#[test]
fn one_read_is_limited_in_bytes_and_a_cut_read_counts_only_the_lines_it_returned() {
    // 400 lines of 600 bytes: well under the line limit, far over the byte limit.
    let long: String = (1..=400)
        .map(|i| format!("{i} {}\n", "x".repeat(600)))
        .collect();
    let r = Room::build(&piece(&["wide.rs"]), &[f("wide.rs", &long)], "").room;
    let out = r.read("wide.rs", 1, 400).expect("reads");
    assert!(out.lines_returned < 400, "{}", out.lines_returned);
    assert!(out.lines_returned > 100, "{}", out.lines_returned);
    assert!(out.text.contains("byte limit"), "the cut is announced");
    let numbered_part = out.text.split("(output stopped").next().unwrap_or("");
    assert!(numbered_part.len() <= super::room::MAX_READ_BYTES);
    assert_eq!(
        out.text.lines().filter(|l| l.contains('\t')).count(),
        out.lines_returned
    );
    // Reading on from where it stopped works.
    let rest = r
        .read("wide.rs", 1 + out.lines_returned, 400)
        .expect("reads");
    assert!(rest.lines_returned > 0);
    // A line longer than the limit cannot be returned at all, and is not counted as read.
    let one_line = "y".repeat(super::room::MAX_READ_BYTES + 10);
    let r = Room::build(&piece(&["min.js"]), &[f("min.js", &one_line)], "").room;
    let none = r.read("min.js", 1, 10).expect("reads");
    assert_eq!(none.lines_returned, 0);
}

#[test]
fn the_number_of_files_the_agent_may_write_is_limited_but_a_rewrite_is_free() {
    let r = room();
    for i in 0..super::room::MAX_WRITE_FILES {
        r.write(&format!("{OUT_DIR}problems-{i}.json"), "[]")
            .expect("under the limit");
    }
    let over = r.write(&format!("{OUT_DIR}one-too-many.json"), "[]");
    assert!(matches!(over, Err(RoomError::Invalid(_))), "{over:?}");
    assert_eq!(r.outputs().len(), super::room::MAX_WRITE_FILES);
    r.write(&format!("{OUT_DIR}problems-0.json"), "[1]")
        .expect("replacing a file adds none");
    assert_eq!(
        r.outputs()
            .get(&format!("{OUT_DIR}problems-0.json"))
            .map(String::as_str),
        Some("[1]")
    );
}

#[test]
fn piece_line_counts_use_the_rule_the_read_tool_numbers_by() {
    let files = vec![
        f("a.rs", "one\ntwo\nthree"),
        f("b.rs", "x\n\n\n"),
        f("empty.rs", ""),
    ];
    let r = Room::build(&piece(&["a.rs", "b.rs", "empty.rs"]), &files, "").room;
    let counts = r.piece_line_counts();
    for (path, lines) in &counts {
        let read = r.read(path, 1, MAX_READ_LINES).expect("reads");
        assert_eq!(read.total_lines, *lines, "{path}");
    }
    assert_eq!(
        counts,
        vec![
            ("a.rs".to_string(), 3),
            ("b.rs".to_string(), 3),
            ("empty.rs".to_string(), 0)
        ]
    );
    assert!(r
        .piece_file_text("a.rs")
        .expect("piece file")
        .contains("three"));
    assert!(r.piece_file_text("_camerata/checklist.md").is_none());
}

#[test]
fn materialize_under_code_puts_the_repository_under_code_and_the_rooms_files_beside_it() {
    let files = vec![
        f("src/main.rs", "fn main() {}\n"),
        f(".claude/settings.json", "{}\n"),
        f(".mcp.json", "{}\n"),
    ];
    let r = Room::build(
        &piece(&["src/main.rs", ".claude/settings.json", ".mcp.json"]),
        &files,
        "# checklist\n",
    )
    .room;
    let dir = tempfile::tempdir().expect("tempdir");
    let written = r.materialize_under_code(dir.path()).expect("materializes");
    assert_eq!(written.len(), r.paths().len());
    for p in ["src/main.rs", ".claude/settings.json", ".mcp.json"] {
        assert!(dir.path().join("code").join(p).is_file(), "{p}");
        assert!(r.contains(p), "{p} is served");
    }
    assert!(dir.path().join("_camerata/checklist.md").is_file());
    assert!(dir.path().join("_camerata/out").is_dir());
    assert!(!dir.path().join(".claude").exists());
    assert!(!dir.path().join(".mcp.json").exists());
    assert!(!dir.path().join("src").exists());
}

#[test]
fn long_lines_are_found_by_character_count() {
    let long = "x".repeat(2_001);
    let ok = "y".repeat(2_000);
    let files = vec![f("a.rs", &format!("short\n{ok}\n{long}\n"))];
    let r = Room::build(&piece(&["a.rs"]), &files, "").room;
    assert_eq!(r.long_lines().get("a.rs"), Some(&vec![3]));
}

#[test]
fn long_lines_count_characters_not_bytes() {
    // 1,500 two-byte characters are 3,000 bytes but 1,500 characters: not a long line.
    let wide = "\u{e9}".repeat(1_500);
    let files = vec![f("a.rs", &format!("{wide}\n"))];
    let r = Room::build(&piece(&["a.rs"]), &files, "").room;
    assert!(r.long_lines().is_empty(), "{:?}", r.long_lines());
}

#[test]
fn disk_path_compares_the_rooms_folder_without_regard_to_case() {
    assert_eq!(Room::disk_path("_camerata/x.md"), "_camerata/x.md");
    assert_eq!(Room::disk_path("_CAMERATA/x.md"), "_CAMERATA/x.md");
    assert_eq!(Room::disk_path("_Camerata/out/y"), "_Camerata/out/y");
    assert_eq!(Room::disk_path("src/a.rs"), "code/src/a.rs");
    assert_eq!(Room::disk_path("_camerata_x/a"), "code/_camerata_x/a");
}

/// Round 1 item 11: a 10,000-character line is read in full by the room's Read (nothing is cut),
/// and the command line transport, whose own Read cuts a line over 2,000 characters, is told
/// about it (`long_lines`) so the file is sent again whole ("read in full or not at all").
/// A single line over the room's 100,000 byte page limit is not covered: see the report.
#[test]
fn a_ten_thousand_character_line_is_read_in_full() {
    let long = "z".repeat(10_000);
    let files = vec![f("a.rs", &format!("short\n{long}\nend\n"))];
    let r = Room::build(&piece(&["a.rs"]), &files, "").room;
    let read = r.read("a.rs", 1, 10).expect("reads");
    assert_eq!(read.lines_returned, 3);
    assert!(read.text.contains(&long), "the whole line is in the answer");
    assert_eq!(r.long_lines().get("a.rs"), Some(&vec![2]));
}

/// V1 item 32 (extends the item 31 invariant): the room serves exactly the files the walk read,
/// which are exactly the files `camerata count` bills, across the admitted text types. The
/// generated, over-limit and agreed-excluded files are not in it.
#[test]
fn the_room_serves_exactly_the_billed_set_including_the_admitted_text_types() {
    let dir = tempfile::tempdir().unwrap();
    let put = |rel: &str, text: &str| {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    put("src/app.js", "const a = 1;\n");
    put("views/page.ejs", "<h1><%- body %></h1>\n");
    put("public/index.html", "<p>hi</p>\n");
    put("Makefile", "run:\n\tnode src/app.js\n");
    put("README.md", "# Title\n");
    put("styles/site.css", "body { color: red; }\n");
    put(
        "Migrations/Init.Designer.cs",
        "// <auto-generated />\nclass A {}\n",
    );
    put("docs/agreed.md", "# left out by agreement\n");
    put(
        "docs/huge.md",
        &"x".repeat(crate::onboard::files::MAX_FILE_BYTES + 1),
    );
    let scope =
        crate::onboard::scope::ScanScope::from_patterns(&["app/docs/agreed.md".to_string()])
            .unwrap()
            .for_repo("acme/app");
    let extracted = crate::onboard::files::read_local_repo_files(dir.path(), &scope).unwrap();

    let model_files = crate::onboard::redact::files_for_model(&extracted.files);
    let all: Vec<&str> = model_files.iter().map(|(p, _)| p.as_str()).collect();
    let room = Room::build(&piece(&all), &model_files, "").room;
    let mut served = room.paths();
    served.retain(|p| !p.starts_with("_camerata"));
    served.sort();
    let mut billed: Vec<String> = extracted.files.iter().map(|(p, _)| p.clone()).collect();
    billed.sort();
    assert_eq!(
        billed,
        [
            "Makefile",
            "README.md",
            "public/index.html",
            "src/app.js",
            "styles/site.css",
            "views/page.ejs"
        ]
    );
    assert_eq!(served, billed, "the room serves what is billed, no more");
    // The piece planner cuts the same set: every billed file is in exactly one piece.
    let pieces = super::pieces::plan_pieces(
        &super::pieces::units_for("acme/app", &model_files),
        &model_files,
        super::pieces::TARGET_BYTES,
        None,
    );
    let mut planned: Vec<String> = pieces.iter().flat_map(|p| p.files.clone()).collect();
    planned.sort();
    assert_eq!(planned, billed, "the pieces cover what is billed, no more");
    for left_out in [
        "Migrations/Init.Designer.cs",
        "docs/agreed.md",
        "docs/huge.md",
    ] {
        assert!(!room.contains(left_out), "{left_out} is not in the room");
    }
    // The count bills the same files.
    let counted = crate::onboard::count::count_repo(dir.path(), &scope).unwrap();
    assert_eq!(counted.total_files, billed.len());
}

// ─── the Edit rule of the room ───────────────────────────────────────────────────────────────

fn written(text: &str) -> Room {
    let r = room();
    r.write("_camerata/out/p.txt", text).expect("write");
    r
}

#[test]
fn an_edit_replaces_the_one_match_and_needs_exactly_one() {
    let r = written("alpha beta gamma");
    r.edit("_camerata/out/p.txt", "beta", "BETA").expect("edit");
    assert_eq!(r.outputs()["_camerata/out/p.txt"], "alpha BETA gamma");
    r.edit("./_camerata/out/p.txt", "gamma", "")
        .expect("a leading ./ names the same file, and new may be empty");
    assert_eq!(r.outputs()["_camerata/out/p.txt"], "alpha BETA ");

    let r = written("one two one");
    assert!(matches!(
        r.edit("_camerata/out/p.txt", "one", "1"),
        Err(RoomError::Invalid(m)) if m.contains("2 places")
    ));
    assert!(matches!(
        r.edit("_camerata/out/p.txt", "three", "3"),
        Err(RoomError::Invalid(m)) if m.contains("was not found")
    ));
    assert_eq!(r.outputs()["_camerata/out/p.txt"], "one two one");
}

#[test]
fn overlapping_matches_count_as_more_than_one() {
    let r = written("aaa");
    assert!(matches!(
        r.edit("_camerata/out/p.txt", "aa", "b"),
        Err(RoomError::Invalid(m)) if m.contains("2 places")
    ));
    assert_eq!(r.outputs()["_camerata/out/p.txt"], "aaa");
    // The same through a multi-byte character.
    let r = written("ééé");
    assert!(r.edit("_camerata/out/p.txt", "éé", "x").is_err());
    r.edit("_camerata/out/p.txt", "é", "x")
        .expect_err("three matches");
    let r = written("aé");
    r.edit("_camerata/out/p.txt", "é", "e").expect("one match");
    assert_eq!(r.outputs()["_camerata/out/p.txt"], "ae");
}

#[test]
fn an_edit_outside_the_out_folder_or_of_an_unwritten_file_is_refused() {
    let r = written("text");
    for path in [
        "src/main.rs",
        "_camerata/checklist.md",
        "_camerata/context/tree.txt",
        "/tmp/p.txt",
        "../p.txt",
        "_camerata/out/",
        "_camerata/out/../../p.txt",
    ] {
        assert!(
            matches!(r.edit(path, "e", "x"), Err(RoomError::OutsideOut(_))),
            "{path}"
        );
    }
    assert!(matches!(
        r.edit("_camerata/out/other.txt", "e", "x"),
        Err(RoomError::NotFound(_))
    ));
    assert!(matches!(
        r.edit("_camerata/out/p.txt", "", "x"),
        Err(RoomError::Invalid(_))
    ));
    assert!(matches!(
        r.edit("_camerata/out/p.txt", "text", "text"),
        Err(RoomError::Invalid(_))
    ));
    assert_eq!(r.outputs()["_camerata/out/p.txt"], "text");
    assert!(r
        .read("src/main.rs", 1, 3)
        .expect("read")
        .text
        .contains("mod util"));
}

#[test]
fn an_edit_cannot_grow_a_file_past_the_write_limit() {
    let r = written("x");
    let big = "y".repeat(super::room::MAX_WRITE_BYTES + 1);
    assert!(matches!(
        r.edit("_camerata/out/p.txt", "x", &big),
        Err(RoomError::Invalid(m)) if m.contains("at most")
    ));
    assert_eq!(r.outputs()["_camerata/out/p.txt"], "x");
}

#[test]
fn an_edit_that_would_break_a_json_file_is_refused_and_a_valid_one_is_kept() {
    let r = room();
    r.write("_camerata/out/p.json", "{\"a\": [1, 2]}")
        .expect("write");
    for (old, new) in [("[1, 2]", "[1, 2"), ("\"a\"", "a"), (":", "")] {
        assert!(
            matches!(
                r.edit("_camerata/out/p.json", old, new),
                Err(RoomError::Invalid(m)) if m.contains("would break the JSON")
            ),
            "{old:?} to {new:?}"
        );
        assert_eq!(r.outputs()["_camerata/out/p.json"], "{\"a\": [1, 2]}");
    }
    r.edit("_camerata/out/p.json", "[1, 2]", "[1, 2, 3]")
        .expect("a valid result is kept");
    assert_eq!(r.outputs()["_camerata/out/p.json"], "{\"a\": [1, 2, 3]}");
    // An edit that repairs a file that was already broken is allowed.
    r.write("_camerata/out/q.JSON", "{\"a\": 1,}")
        .expect("write");
    assert!(r.edit("_camerata/out/q.JSON", "x", "y").is_err());
    r.edit("_camerata/out/q.JSON", ",}", "}").expect("repair");
    // A file that is not JSON is not checked.
    r.write("_camerata/out/n.txt", "not json").expect("write");
    r.edit("_camerata/out/n.txt", "not", "still not")
        .expect("plain text");
}

// ─── the plain read of the checklist ─────────────────────────────────────────────────────────

fn room_with_checklist(text: &str) -> Room {
    Room::build(&piece(&["src/main.rs"]), &repo(), text).room
}

#[test]
fn the_checklist_is_served_plain_byte_for_byte_whatever_its_line_ends() {
    for text in [
        "# Checklist\n\nline one\nline two\n",
        "no final line end",
        "crlf line\r\nsecond\r\n\r\nlast\r\n",
        "tab\there\n  indented\n\n\n",
        "",
    ] {
        let r = room_with_checklist(text);
        let out = r
            .read_plain("_camerata/checklist.md", 1, 100_000)
            .expect("plain read");
        assert_eq!(out.text, text, "{text:?}");
        assert_eq!(out.lines_returned, text.lines().count());
        assert_eq!(out.total_lines, text.lines().count());
    }
}

#[test]
fn the_plain_read_has_no_byte_limit_and_still_pages_by_lines() {
    let big: String = (1..=1_500)
        .map(|i| format!("{i} {}\n", "x".repeat(150)))
        .collect();
    assert!(big.len() > super::room::MAX_READ_BYTES);
    let r = room_with_checklist(&big);
    let whole = r
        .read_plain("./_camerata/checklist.md", 1, MAX_READ_LINES)
        .expect("whole");
    assert_eq!(whole.text, big, "past the byte limit of the numbered read");
    assert_eq!(whole.lines_returned, 1_500);
    // The numbered read of the same text does stop at the byte limit.
    let numbered = r
        .read("_camerata/checklist.md", 1, MAX_READ_LINES)
        .expect("numbered");
    assert!(numbered.lines_returned < 1_500);

    let page = r.read_plain("_camerata/checklist.md", 3, 2).expect("page");
    let expected: String = big.split_inclusive('\n').skip(2).take(2).collect();
    assert_eq!(
        (page.text, page.first_line, page.lines_returned),
        (expected, 3, 2)
    );
    let past = r
        .read_plain("_camerata/checklist.md", 2_000, 5)
        .expect("past end");
    assert_eq!(
        (past.text.as_str(), past.lines_returned, past.total_lines),
        ("", 0, 1_500)
    );
}

#[test]
fn the_plain_read_serves_no_file_but_the_checklist() {
    let r = room();
    for path in [
        "src/main.rs",
        "_camerata/context/tree.txt",
        "_camerata/context/neighbours.md",
        "_Camerata/Checklist.md",
        "_camerata/out/x.json",
    ] {
        assert!(r.read_plain(path, 1, 10).is_err(), "{path}");
    }
    assert!(matches!(
        r.read_plain("../_camerata/checklist.md", 1, 10),
        Err(RoomError::Invalid(_))
    ));
}

// ─── the grouped tree ────────────────────────────────────────────────────────────────────────

/// Paths with deep folders, a file and a folder sharing a name, folders that sort between each
/// other oddly, root files, a leading space and a multi-byte letter.
fn tree_sample() -> Vec<&'static str> {
    vec![
        "Cargo.toml",
        "README.md",
        "src.rs",
        "src/a/b/c/deep.rs",
        "src/a/b/c/deeper.rs",
        "src/a/b/mod.rs",
        "src/a/mod.rs",
        "src/lib.rs",
        "src/util.rs",
        "src/util/mod.rs",
        "src/util/strings.rs",
        "src-x/y.rs",
        "src.d/z.rs",
        "docs/guide/caf\u{e9}.md",
        "docs/ spaced name.md",
        " odd folder/ odd file.txt",
        "tests/api/one.rs",
        "tests/api/two.rs",
    ]
}

fn sorted(mut paths: Vec<String>) -> Vec<String> {
    paths.sort_unstable();
    paths
}

#[test]
fn the_grouped_tree_expands_back_to_the_same_paths() {
    let mut paths = tree_sample();
    paths.sort_unstable();
    let grouped = group_tree(&paths);
    let back = expand_tree(&grouped);
    assert_eq!(
        sorted(back.clone()),
        paths.iter().map(|p| p.to_string()).collect::<Vec<_>>(),
        "no path is lost, added or changed:\n{grouped}"
    );
    assert_eq!(back.len(), paths.len(), "no path is listed twice");
}

#[test]
fn the_grouped_tree_round_trips_every_shape_of_input() {
    for paths in [
        vec![],
        vec!["only.rs"],
        vec!["a/b.rs"],
        vec!["a.rs", "b.rs", "c.rs"],
        vec!["a/b/c/d/e/f.rs"],
        vec!["x/a.rs", "x/b/c.rs", "x/d.rs"],
        vec!["dir/file with spaces.txt", "dir/.hidden", "dir/ends.dot."],
    ] {
        let mut paths = paths;
        paths.sort_unstable();
        let back = expand_tree(&group_tree(&paths));
        assert_eq!(
            sorted(back),
            paths.iter().map(|p| p.to_string()).collect::<Vec<_>>(),
            "{paths:?}"
        );
    }
}

#[test]
fn the_grouped_tree_writes_each_folder_once_and_is_smaller_than_one_path_a_line() {
    let mut paths = tree_sample();
    paths.sort_unstable();
    let grouped = group_tree(&paths);
    let body = grouped
        .strip_prefix(&format!("{TREE_HEADER}\n"))
        .expect("the header leads");
    // A sample with one or two files a folder is not smaller (each folder line and indent costs);
    // the saving is for folders that hold several files, as in a real repository.
    let deep: Vec<String> = (0..40)
        .map(|i| {
            format!(
                "crates/server/src/handlers/{}/file_{i}.rs",
                ["a", "b", "c"][i % 3]
            )
        })
        .collect();
    let mut deep: Vec<&str> = deep.iter().map(String::as_str).collect();
    deep.sort_unstable();
    let deep_flat: String = deep.iter().map(|p| format!("{p}\n")).collect();
    let deep_grouped = group_tree(&deep);
    let deep_body = deep_grouped
        .strip_prefix(&format!("{TREE_HEADER}\n"))
        .expect("the header leads");
    assert!(
        deep_body.len() < deep_flat.len(),
        "grouped {} bytes (header left out), flat {} bytes",
        deep_body.len(),
        deep_flat.len()
    );
    for folder in ["src/a/b/c/", "src/util/", "tests/api/", "docs/guide/"] {
        assert_eq!(
            grouped.lines().filter(|l| *l == folder).count(),
            1,
            "{folder} is written once:\n{grouped}"
        );
    }
    assert!(
        !grouped.contains("src/a/b/c/deep.rs"),
        "no path prefix before a file"
    );
    assert!(
        body.starts_with("./\n  Cargo.toml\n  README.md\n  src.rs\n"),
        "root files come first, under `./`:\n{grouped}"
    );
}

#[test]
fn the_room_serves_the_grouped_tree_for_a_repository_of_many_folders() {
    let files: Vec<(String, String)> = tree_sample()
        .iter()
        .map(|p| f(p, "// x\n"))
        .chain([f("src/main.rs", "fn main() {}\n")])
        .collect();
    let r = Room::build(&piece(&["src/main.rs"]), &files, "# checklist\n").room;
    let stored = r
        .file_pairs()
        .into_iter()
        .find(|(p, _)| p == "_camerata/context/tree.txt")
        .expect("tree")
        .1;
    let mut expected: Vec<String> = files.iter().map(|(p, _)| p.clone()).collect();
    expected.sort_unstable();
    assert_eq!(sorted(expand_tree(&stored)), expected);
    // The agent reads it through the Read tool like any file.
    let read = r
        .read("_camerata/context/tree.txt", 1, 1_000)
        .expect("read");
    assert!(read.text.contains("src/a/b/c/\n"), "{}", read.text);
}

#[test]
fn a_search_of_the_tree_returns_bare_names_and_the_header_says_where_the_folder_is() {
    let r = room();
    let hits = r
        .grep("main", Some("_camerata/context/tree.txt"))
        .expect("grep");
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].text, "  main.rs", "no folder in the hit");
    let tree = r
        .file_pairs()
        .into_iter()
        .find(|(p, _)| p == "_camerata/context/tree.txt")
        .expect("tree")
        .1;
    let lines: Vec<&str> = tree.lines().collect();
    let at = hits[0].line - 1;
    let folder = lines[..at]
        .iter()
        .rev()
        .find(|l| l.ends_with('/'))
        .expect("a folder line above");
    assert_eq!(
        *folder, "src/",
        "the nearest line above that ends with / is the folder"
    );
}

#[test]
fn a_checklist_over_the_line_cap_ends_with_a_notice_that_gives_the_next_offset() {
    let lines = MAX_READ_LINES + 500;
    let text: String = (1..=lines).map(|i| format!("rule line {i}\n")).collect();
    let r = room_with_checklist(&text);
    let first = r
        .read_plain("_camerata/checklist.md", 1, MAX_READ_LINES)
        .expect("first page");
    let cut: String = text.split_inclusive('\n').take(MAX_READ_LINES).collect();
    assert_eq!(
        first.text,
        format!("{cut}500 more lines; read again with offset 2001 to see them.\n")
    );
    assert_eq!(
        first.lines_returned, MAX_READ_LINES,
        "the notice is not a line read"
    );
    // The offset it names reads the rest, with no notice, and the two pages are the whole text.
    let rest = r
        .read_plain("_camerata/checklist.md", 2_001, MAX_READ_LINES)
        .expect("rest");
    assert_eq!(format!("{cut}{}", rest.text), text);
    assert_eq!(rest.lines_returned, 500);
    // A checklist that fits, and a page the model's own limit ends, carry no notice.
    let exact: String = (1..=MAX_READ_LINES).map(|i| format!("l{i}\n")).collect();
    let r = room_with_checklist(&exact);
    assert_eq!(
        r.read_plain("_camerata/checklist.md", 1, MAX_READ_LINES)
            .expect("exact")
            .text,
        exact
    );
    let r = room_with_checklist(&text);
    let short = r
        .read_plain("_camerata/checklist.md", 1, 10)
        .expect("short");
    assert!(!short.text.contains("more lines"), "{}", short.text);
}

#[test]
fn the_names_left_out_stand_beside_the_tree_only_when_there_are_some() {
    use super::room::NOT_SHOWN_PATH;
    use crate::onboard::left_out_names::LeftOutNames;
    let plain = room();
    let same = room().with_left_out(&LeftOutNames::default());
    assert_eq!(same.file_pairs(), plain.file_pairs());

    let all = [f("src/main.rs", ""), f("web/package-lock.json", "")];
    let names = LeftOutNames::default().and_unchanged(&all, &all[..1]);
    let named = room().with_left_out(&names);
    let shown = named.read(NOT_SHOWN_PATH, 1, MAX_READ_LINES).unwrap().text;
    assert!(shown.contains("web/package-lock.json"), "{shown}");
    // The tree still lists only what the room can show, and nothing is owed or served anew.
    let tree = |r: &Room| {
        r.read("_camerata/context/tree.txt", 1, MAX_READ_LINES)
            .unwrap()
            .text
    };
    assert_eq!(tree(&named), tree(&plain));
    assert_eq!(named.piece_files(), plain.piece_files());
    assert!(named.extra_files().is_empty());
    assert!(named.read("web/package-lock.json", 1, 10).is_err());
}
