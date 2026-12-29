//! The files a part is linked to by a name (`CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS`).

use super::room::{Room, Serves};
use super::Piece;
use crate::name_links::NameLinks;

const NEIGHBOURS: &str = "_camerata/context/neighbours.md";
const LOOK_FIRST: &str = "_camerata/context/context-files.txt";

fn repo(sender: &str) -> Vec<(String, String)> {
    let job = format!(
        "import {{ save }} from './save';\n\
         export const r = inngest.createFunction({{ id: 'r' }}, {{ event: 'report/asked' }}, save);\n// {}\n",
        "padding ".repeat(400)
    );
    [
        ("jobs/report.ts", job.as_str()),
        ("jobs/save.ts", "export const save = () => {};\n"),
        ("web/start.ts", sender),
        ("web/other.ts", "export const other = 1;\n"),
    ]
    .map(|(p, t)| (p.to_string(), t.to_string()))
    .to_vec()
}

const SENDER: &str = "await inngest.send({ name: 'report/asked', data: { path: row.path } });\n";

fn room(files: &[(String, String)], linked: bool) -> Room {
    room_serving(files, linked, Serves::Linked)
}

fn room_serving(files: &[(String, String)], linked: bool, serves: Serves) -> Room {
    let piece = Piece {
        key: "acme/app#1:00000000".into(),
        unit: "acme/app".into(),
        files: vec!["jobs/report.ts".into()],
    };
    let links = linked.then(|| NameLinks::read(files));
    Room::build_serving(&piece, files, "# checklist\n", serves, links.as_ref()).room
}

/// The cheap cause: the job's part is shown the file that sends its event, which it never imports.
#[test]
fn the_part_of_a_job_is_shown_the_file_that_sends_its_event() {
    let files = repo(SENDER);
    let without = room(&files, false);
    assert_eq!(without.context_files(), ["jobs/save.ts".to_string()]);
    assert!(!without.contains("web/start.ts"));

    let with = room(&files, true);
    assert_eq!(
        with.context_files(),
        ["jobs/save.ts".to_string(), "web/start.ts".to_string()]
    );
    let told = with
        .file_pairs()
        .into_iter()
        .find(|(p, _)| p == NEIGHBOURS)
        .unwrap()
        .1;
    assert!(
        told.contains("  web/start.ts\n    line 1: sends to the event `report/asked`\n"),
        "{told}"
    );
    assert!(!told.contains("web/other.ts"), "{told}");
}

/// A sender that is too long for the budget is quoted around the place that sends.
#[test]
fn a_long_sender_is_quoted_where_it_sends() {
    let long = format!("{}{SENDER}{}", "a();\n".repeat(900), "b();\n".repeat(900));
    let room = room(&repo(&long), true);
    assert!(!room.contains("web/start.ts"));
    let told = room
        .file_pairs()
        .into_iter()
        .find(|(p, _)| p == NEIGHBOURS)
        .unwrap()
        .1;
    assert!(
        told.contains("901 | await inngest.send({ name: 'report/asked'"),
        "{told}"
    );
    assert!(
        told.contains("893 | a();") && !told.contains("892 |"),
        "{told}"
    );
    assert!(
        told.contains("909 | b();") && !told.contains("910 |"),
        "{told}"
    );
}

/// A room that serves every file has the long sender whole, so nothing of it is quoted, and the
/// list of where to look first names it.
#[test]
fn a_room_with_every_file_names_the_sender_and_quotes_nothing() {
    let long = format!("{}{SENDER}{}", "a();\n".repeat(900), "b();\n".repeat(900));
    let room = room_serving(&repo(&long), true, Serves::EveryFile);
    assert!(room.contains("web/start.ts") && room.contains("web/other.ts"));
    let pairs = room.file_pairs();
    let text = |path: &str| &pairs.iter().find(|(p, _)| p == path).unwrap().1;
    assert!(
        text(NEIGHBOURS).contains("  web/start.ts\n    line 901: sends to the event"),
        "{}",
        text(NEIGHBOURS)
    );
    assert!(!text(NEIGHBOURS).contains("893 | a();"));
    let listed = text(LOOK_FIRST);
    assert_eq!(listed, "jobs/save.ts\nweb/start.ts\n");
}

/// A credential in a linked file is masked like in every other file the room shows.
#[test]
fn what_is_quoted_from_a_linked_file_holds_no_credential() {
    let key = ["AKIA", "IOSFODNN7", "EXAMQLE"].concat();
    let long = format!("{}const k = '{key}';\n{SENDER}", "a();\n".repeat(1800));
    let told = room(&repo(&long), true)
        .file_pairs()
        .into_iter()
        .find(|(p, _)| p == NEIGHBOURS)
        .unwrap()
        .1;
    assert!(told.contains("1802 | await inngest.send"), "{told}");
    assert!(!told.contains(&key), "{told}");
}

/// Switched off, and switched on where no name links anything, the room is the one from before.
#[test]
fn without_a_link_the_room_stays_byte_for_byte() {
    let files = repo("export const nothing = 1;\n");
    let before = Room::build(
        &Piece {
            key: "acme/app#1:00000000".into(),
            unit: "acme/app".into(),
            files: vec!["jobs/report.ts".into()],
        },
        &files,
        "# checklist\n",
    )
    .room;
    for linked in [false, true] {
        assert_eq!(room(&files, linked).file_pairs(), before.file_pairs());
    }
}
