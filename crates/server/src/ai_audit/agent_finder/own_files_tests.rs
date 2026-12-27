//! The agent's own notes in Claude Code's scratch folder, and every way that must not pass for them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::super::cli_agent::{parse_session_in, ParsedSession};
use super::*;

const ROOM: &str = "/Users/auditor/state/finder-rooms/room-3d4f-ab_c";
const PROJECT: &str = "-Users-auditor-state-finder-rooms-room-3d4f-ab-c";
const SESSION: &str = "075f67c6-9223-445c-bafa-63e45a790ca5";
const TEMP: &str = "/private/tmp/claude-501";

fn scratch(temp: &str, project: &str, session: &str, file: &str) -> String {
    format!("{temp}/{project}/{session}/scratchpad/{file}")
}

fn notes() -> String {
    scratch(TEMP, PROJECT, SESSION, "notes.md")
}

fn init() -> String {
    json!({"type": "system", "subtype": "init", "session_id": SESSION}).to_string()
}

/// A call and its result in the shape Claude Code 2.1.358 prints them. `kind` is the `type` of its
/// own account of the result; `None` = the call was refused.
fn step(n: usize, tool: &str, input: Value, kind: Option<&str>) -> String {
    let id = format!("toolu_{n:04}");
    let used = json!({"type": "assistant", "session_id": SESSION, "message": {"content": [
        {"type": "tool_use", "id": id, "name": tool, "input": input}]}});
    let mut result = json!({"type": "tool_result", "tool_use_id": id, "content": "1\tnote"});
    let mut account = json!("Error: File is in a directory that is denied");
    match kind {
        Some(kind) => account = json!({"type": kind}),
        None => result["is_error"] = json!(true),
    }
    let answer = json!({"type": "user", "session_id": SESSION, "tool_use_result": account,
        "message": {"content": [result]}});
    format!("{used}\n{answer}")
}

fn write(n: usize, path: &str, kind: Option<&str>) -> String {
    step(n, "Write", json!({"file_path": path, "content": "x"}), kind)
}

fn edit(n: usize, path: &str) -> String {
    let input = json!({"file_path": path, "old_string": "x", "new_string": "y"});
    step(n, "Edit", input, Some("update"))
}

fn read(n: usize, path: &str) -> String {
    step(n, "Read", json!({"file_path": path}), Some("text"))
}

fn grep(n: usize, path: &str) -> String {
    let input = json!({"pattern": "x", "path": path});
    step(n, "Grep", input, Some("content"))
}

fn parse_with(steps: &[String], temp: &Path, room: &Path) -> ParsedSession {
    let folders = ClaudeFolders {
        roots: vec![room.to_path_buf()],
        state: PathBuf::from("/Users/auditor/.claude"),
        temp: vec![temp.to_path_buf()],
    };
    let stream = format!("{}\n{}", init(), steps.join("\n"));
    parse_session_in(&stream, &BTreeMap::new(), &folders)
}

fn parse(steps: &[String]) -> ParsedSession {
    parse_with(steps, Path::new(TEMP), Path::new(ROOM))
}

/// Found in one of our own inspections: a part of 70 files was thrown away at its end because the
/// agent had kept its progress notes in the scratch folder of its own session.
#[test]
fn notes_the_agent_made_in_its_own_scratch_folder_are_not_outside() {
    let at = notes();
    let parsed = parse(&[
        write(1, &at, Some("create")),
        edit(2, &at),
        edit(3, &at),
        read(4, &at),
        grep(5, &at),
        write(6, &at, Some("update")),
    ]);
    assert!(parsed.outside.is_empty(), "{:?}", parsed.outside);
    assert!(
        parsed.trace.is_empty(),
        "it covers nothing: {:?}",
        parsed.trace
    );
}

#[test]
fn a_note_that_claude_code_refused_to_write_left_nothing_and_is_not_outside() {
    let parsed = parse(&[write(1, &notes(), None)]);
    assert!(parsed.outside.is_empty(), "{:?}", parsed.outside);
    // The folder of a refused call may carry an id its records do not show.
    let inner = scratch(TEMP, PROJECT, "8ccdfb64-9a03", "notes.md");
    let refused_edit = json!({"file_path": inner, "old_string": "x", "new_string": "y"});
    let parsed = parse(&[write(1, &inner, None), step(2, "Edit", refused_edit, None)]);
    assert!(parsed.outside.is_empty(), "{:?}", parsed.outside);
    // It made no file, so a read of it is not a read of the agent's own note.
    let parsed = parse(&[write(1, &notes(), None), read(2, &notes())]);
    assert_eq!(parsed.outside, [notes()]);
}

#[test]
fn a_file_in_the_scratch_folder_that_this_call_did_not_make_is_outside() {
    let at = notes();
    let other = scratch(TEMP, PROJECT, SESSION, "other.md");
    for steps in [
        vec![read(1, &at)],
        vec![grep(1, &at)],
        vec![edit(1, &at)],
        // It was there before the first Write.
        vec![write(1, &at, Some("update"))],
        // The record does not say.
        vec![write(1, &at, Some("text"))],
        // The read came first.
        vec![read(1, &at), write(2, &at, Some("create"))],
    ] {
        let parsed = parse(&steps);
        assert_eq!(parsed.outside, std::slice::from_ref(&at), "{steps:?}");
    }
    let parsed = parse(&[write(1, &at, Some("create")), read(2, &other)]);
    assert_eq!(parsed.outside, [other]);
}

#[test]
fn every_other_place_under_the_temp_folder_is_outside() {
    // Another session: nothing there is written, read or searched.
    let other = scratch(TEMP, PROJECT, "11111111-2222-3333", "notes.md");
    for steps in [
        vec![write(1, &other, Some("create"))],
        vec![read(1, &other)],
        vec![grep(1, &other)],
    ] {
        assert_eq!(
            parse(&steps).outside,
            std::slice::from_ref(&other),
            "{steps:?}"
        );
    }
    let cases = [
        // Another room, another user.
        scratch(
            TEMP,
            "-Users-auditor-state-finder-rooms-room-OTHER",
            SESSION,
            "notes.md",
        ),
        scratch("/private/tmp/claude-502", PROJECT, SESSION, "notes.md"),
        // Beside the scratch folder, and the folder itself.
        format!("{TEMP}/{PROJECT}/{SESSION}/tasks/notes.md"),
        format!("{TEMP}/{PROJECT}/{SESSION}/scratchpad"),
        "/private/tmp/notes.md".to_string(),
        // The same place, not written plainly.
        scratch(TEMP, PROJECT, SESSION, "../../other/scratchpad/notes.md"),
        scratch(TEMP, PROJECT, SESSION, "a/../notes.md"),
        scratch(TEMP, PROJECT, SESSION, "./notes.md"),
        scratch(TEMP, PROJECT, SESSION, "/notes.md"),
    ];
    for at in cases {
        for steps in [
            vec![write(1, &at, Some("create"))],
            vec![write(1, &at, None)],
        ] {
            let parsed = parse(&steps);
            assert_eq!(parsed.outside, std::slice::from_ref(&at), "{steps:?}");
        }
    }
}

#[test]
fn the_scratch_folder_itself_is_never_listed_or_searched() {
    let at = notes();
    let folder = at.strip_suffix("/notes.md").unwrap();
    for (tool, input) in [
        ("LS", json!({"path": folder})),
        ("Glob", json!({"pattern": "*", "path": folder})),
        ("Glob", json!({"pattern": at})),
        ("Grep", json!({"pattern": "x", "path": folder})),
        ("Grep", json!({"pattern": "x", "path": at, "glob": "../**"})),
    ] {
        let made = write(1, &at, Some("create"));
        let parsed = parse(&[made, step(2, tool, input.clone(), Some("text"))]);
        assert!(!parsed.outside.is_empty(), "{tool} {input}");
    }
}

/// Claude Code's own folders can carry another session id than its records. A saved result names
/// it, and only then does the scratch folder of that id belong to this call.
#[test]
fn the_session_a_saved_result_names_is_this_call_too() {
    let inner = "8ccdfb64-9a03-4c27-b8bf-c0ed33b9a01a";
    let at = scratch(TEMP, PROJECT, inner, "notes.md");
    assert_eq!(
        parse(&[write(1, &at, Some("create"))]).outside,
        std::slice::from_ref(&at)
    );
    let saved = |project: &str| {
        let path = format!(
            "/Users/auditor/.claude/projects/{project}/{inner}/tool-results/toolu_0002.txt"
        );
        let text = format!(
            "<persisted-output>\nOutput too large. Full output saved to: {path}\n</persisted-output>"
        );
        let used = json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": "toolu_0002", "name": "Grep", "input": {"pattern": "x"}}]}});
        let answer = json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "toolu_0002", "content": text}]}});
        format!("{used}\n{answer}")
    };
    let parsed = parse(&[write(1, &at, Some("create")), saved(PROJECT)]);
    assert!(parsed.outside.is_empty(), "{:?}", parsed.outside);
    let parsed = parse(&[write(1, &at, Some("create")), saved("-Users-auditor-else")]);
    assert_eq!(parsed.outside, std::slice::from_ref(&at));

    // Claude Code's first record can name the scratch folder itself.
    let folders = ClaudeFolders {
        roots: vec![PathBuf::from(ROOM)],
        state: PathBuf::from("/Users/auditor/.claude"),
        temp: vec![PathBuf::from(TEMP)],
    };
    for (named, outside) in [(inner, 0), ("22222222-3333", 1)] {
        let mut first: Value = serde_json::from_str(&init()).unwrap();
        first["any_name"] = json!(format!("{TEMP}/{PROJECT}/{named}/scratchpad"));
        let stream = format!("{first}\n{}", write(1, &at, Some("create")));
        let parsed = parse_session_in(&stream, &BTreeMap::new(), &folders);
        assert_eq!(parsed.outside.len(), outside, "{named}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_on_the_way_to_a_note_makes_it_outside() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let temp = base.join("claude-501");
    let elsewhere = base.join("elsewhere");
    let folder = temp.join(PROJECT).join(SESSION).join("scratchpad");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    let check = |file: &str| {
        let at = folder.join(file).to_string_lossy().into_owned();
        let steps = [write(1, &at, Some("create")), read(2, &at)];
        (parse_with(&steps, &temp, Path::new(ROOM)).outside, at)
    };

    std::fs::write(folder.join("notes.md"), "x").unwrap();
    assert!(check("notes.md").0.is_empty());

    // The file is a link, then a folder on the way, then the scratch folder.
    symlink(elsewhere.join("secret.md"), folder.join("link.md")).unwrap();
    symlink(&elsewhere, folder.join("sub")).unwrap();
    for file in ["link.md", "sub/notes.md"] {
        let (outside, at) = check(file);
        assert_eq!(outside, [at.clone(), at], "{file}");
    }
    std::fs::remove_dir_all(&folder).unwrap();
    symlink(&elsewhere, &folder).unwrap();
    let (outside, at) = check("notes.md");
    assert_eq!(outside, [at.clone(), at]);
}

#[cfg(unix)]
#[test]
fn a_temp_folder_that_is_itself_a_link_holds_no_note() {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let real = base.join("elsewhere");
    let scratch = |temp: &Path| temp.join(PROJECT).join(SESSION).join("scratchpad");
    std::fs::create_dir_all(scratch(&real)).unwrap();
    let link = base.join("claude-501");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    for (temp, outside) in [(&real, 0), (&link, 2)] {
        let at = scratch(temp)
            .join("notes.md")
            .to_string_lossy()
            .into_owned();
        let steps = [write(1, &at, Some("create")), read(2, &at)];
        let parsed = parse_with(&steps, temp, Path::new(ROOM));
        assert_eq!(parsed.outside.len(), outside, "{at}");
    }
}

/// Claude Code's account of a record is about one result. With several in the record nobody can say
/// which of them made a file.
#[test]
fn a_record_with_several_results_proves_no_new_file() {
    let at = notes();
    let used = |id: &str, path: &str| {
        json!({"type": "assistant", "session_id": SESSION, "message": {"content": [
            {"type": "tool_use", "id": id, "name": "Write",
             "input": {"file_path": path, "content": "x"}}]}})
    };
    let result = |id: &str| json!({"type": "tool_result", "tool_use_id": id, "content": "done"});
    let answer = |results: Vec<Value>| {
        json!({"type": "user", "session_id": SESSION, "tool_use_result": {"type": "create"},
            "message": {"content": results}})
    };
    let other = scratch(TEMP, PROJECT, SESSION, "other.md");
    let (a, b) = (used("toolu_a", &at), used("toolu_b", &other));
    let both = answer(vec![result("toolu_a"), result("toolu_b")]);
    let parsed = parse(&[format!("{a}\n{b}\n{both}")]);
    assert_eq!(parsed.outside, [at.clone(), other]);
    let one = answer(vec![result("toolu_a")]);
    assert!(parse(&[format!("{a}\n{one}")]).outside.is_empty());
}

#[test]
fn on_a_machine_whose_temp_folder_is_not_known_every_note_there_is_outside() {
    let folders = ClaudeFolders {
        roots: vec![PathBuf::from(ROOM)],
        state: PathBuf::from("/Users/auditor/.claude"),
        temp: Vec::new(),
    };
    let stream = format!("{}\n{}", init(), write(1, &notes(), Some("create")));
    let parsed = parse_session_in(&stream, &BTreeMap::new(), &folders);
    assert_eq!(parsed.outside, [notes()]);
}
