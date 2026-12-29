//! What a person reads: the differences, and one line for each cause of "can't tell".

use super::super::{notes, Note};
use super::{repo, Seen};

fn lines(seen: &Seen) -> Vec<String> {
    let line = |note: &Note| {
        let places = note.places.iter();
        let places: Vec<String> = places
            .map(|(_, place)| format!("{}:{}", place.file, place.line))
            .collect();
        format!("{} {}: {}", note.messages, note.cause, places.join(" "))
    };
    notes(&seen.lists, &seen.found).iter().map(line).collect()
}

/// Many messages, one helper: one line.
#[test]
fn one_cause_is_one_line_with_its_number_and_places() {
    let server = "import { Server } from \"socket.io\";\nconst io = new Server(1);\nio.on(\"connection\", (s) => {\n  s.on(\"a\", f);\n  s.on(\"b\", f);\n  s.on(\"c\", f);\n});\n";
    let bus = "import { io } from \"socket.io-client\";\nconst s = io();\nexport const send = (kind) => s.emit(kind);\nwindow.send = send;\n";
    let seen = repo(&[("server/io.ts", server), ("lib/bus.ts", bus)]);
    assert_eq!(seen.found.rows(), 0);
    assert_eq!(
        lines(&seen),
        ["4 a name that is put together at run time could fit: lib/bus.ts:3"]
    );
    let page = "socket.on(\"x\");\n";
    let python = "tell(\"a\")\ntell(\"b\")\n";
    let app = "import { io } from \"socket.io-client\";\nio().emit(\"c\");\n";
    let seen = repo(&[
        ("server/io.ts", server),
        ("web/a.ts", app),
        ("jobs/a.py", python),
        ("web/old.vue", page),
    ]);
    assert_eq!(
        lines(&seen),
        ["2 the name also stands here, and this is not read as a sender or a receiver: jobs/a.py:1 jobs/a.py:2"]
    );
}

/// A name with a mistake in it has two halves and is read as one.
#[test]
fn two_halves_of_a_mistake_are_one_row() {
    let jobs = "import { Queue, Worker } from \"bullmq\";\nnew Queue(\"mail\").add(\"welcom\", {});\nnew Worker(\"mail\", async (job) => { if (job.name === \"welcome\") await a(); });\n";
    let seen = repo(&[("a.ts", jobs)]);
    assert_eq!(seen.found.differences.len(), 2);
    assert_eq!(seen.found.rows(), 1);
    assert_eq!(lines(&seen), Vec::<String>::new());
}

/// Tools without a reader are named once, and a place that hides nothing isn't named at all.
#[test]
fn a_tool_that_is_not_read_is_one_line() {
    let socket = "const ws = new WebSocket(\"wss://x\");\nws.send(\"a\");\n";
    let seen = repo(&[("a.ts", socket), ("b.ts", socket)]);
    assert_eq!(
        lines(&seen),
        ["0 messages of this kind are not read: Web sockets, messages without a type: a.ts:2 b.ts:2"]
    );
}

/// The operator's lines: the numbers, one line for a pair, and what nobody can tell.
#[test]
fn the_operator_reads_each_difference_and_each_note_once() {
    let seen = repo(&[
        (
            "src/send.ts",
            "import { Queue } from \"bullmq\";\nconst mail = new Queue(\"mail\");\nexport const go = () => mail.add(\"send-receipt\", {});\n",
        ),
        (
            "src/work.ts",
            "import { Worker } from \"bullmq\";\nnew Worker(\"mail\", async (job) => {\n  if (job.name === \"send-reciept\") await receipt(job.data);\n});\n",
        ),
    ]);
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(
        lines,
        [
            "Sent in 1, received in 1, to look at: 1.",
            "For a person to decide: `send-reciept` on `mail` (BullMQ jobs) is received in \
             acme/shop src/work.ts:3, and nothing sends it. `send-receipt` in acme/shop \
             src/send.ts:3 is nearly the same name.",
        ]
    );
    let none = repo(&[("src/a.ts", "export const a = 1;\n")]);
    assert!(none.found.lines(&none.lists).is_empty());
}
