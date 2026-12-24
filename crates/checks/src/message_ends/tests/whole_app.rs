//! One small made-up restaurant app that uses all four libraries, in two repositories: with one
//! fault for each library, and the same app written correctly.

use super::{linked, repos, Seen};
use crate::message_ends::{Difference, Outcome};

const NAMES: &str = "export const EVENTS = { paid: \"order/paid\", closed: \"order/closed\" } as const;\nexport const JOBS = { receipt: \"send-receipt\", report: \"day-report\" } as const;\n";
const QUEUES: &str =
    "import { Queue } from \"bullmq\";\nexport const mail = new Queue(\"mail\", { connection });\n";
const WORKER: &str = "import { Worker } from \"bullmq\";\nimport { JOBS } from \"./names\";\nimport { receipt, report } from \"./mails\";\nconst handlers = { [JOBS.receipt]: receipt, [JOBS.report]: report };\nnew Worker(\"mail\", async (job) => {\n  const run = handlers[job.name];\n  if (!run) throw new Error(`unknown job ${job.name}`);\n  await run(job.data);\n}, { connection });\n";
const INNGEST: &str = "import { Inngest } from \"inngest\";\nimport { EVENTS } from \"./names\";\nimport { mail } from \"./queues\";\nexport const inngest = new Inngest({ id: \"bistro\" });\nexport const close = inngest.createFunction(\n  { id: \"close\" },\n  { event: EVENTS.closed },\n  async ({ step }) => { await step.run(\"report\", () => mail.add(\"day-report\", {})); },\n);\nexport const pay = inngest.createFunction(\n  { id: \"pay\" },\n  { event: EVENTS.paid },\n  async ({ event }) => { await mail.add(\"RECEIPT\", event.data); },\n);\n";
const SERVER: &str = "import { Server } from \"socket.io\";\nimport { inngest } from \"./inngest\";\nimport { EVENTS } from \"./names\";\nimport { kitchen } from \"./kitchen\";\nconst io = new Server(http);\nio.on(\"connection\", (socket) => {\n  socket.on(\"table:join\", (id) => socket.join(id));\n  socket.on(\"order:pay\", async (order) => {\n    await inngest.send({ name: EVENTS.paid, data: order });\n    io.to(order.table).emit(\"order:paid\", order.id);\n    await kitchen.send({ type: \"broadcast\", event: \"order_paid\", payload: order });\n  });\n  socket.on(\"disconnect\", () => {});\n});\nexport const closeDay = () => inngest.send({ name: \"CLOSED\", data: {} });\n";
const KITCHEN: &str = "import { createClient } from \"@supabase/supabase-js\";\nexport const kitchen = createClient(url, key).channel(\"kitchen\");\n";
const SCREEN: &str = "import { createClient } from \"@supabase/supabase-js\";\nconst line = createClient(url, key).channel(\"kitchen\");\nline.on(\"broadcast\", { event: \"ORDER_PAID\" }, ({ payload }) => show(payload)).subscribe();\n";
const PHONE: &str = "import { io } from \"socket.io-client\";\nconst socket = io(import.meta.env.VITE_URL);\nsocket.on(\"connect\", () => socket.emit(\"table:join\", table));\nsocket.on(\"ORDER:PAID\", (id) => thank(id));\nexport const pay = (order) => socket.emit(\"order:pay\", order);\n";

/// The app with these four names in it.
fn app(receipt: &str, closed: &str, screen: &str, phone: &str) -> Seen {
    let inngest = INNGEST.replace("RECEIPT", receipt);
    let server = SERVER.replace("CLOSED", closed);
    let screen = SCREEN.replace("ORDER_PAID", screen);
    let phone = PHONE.replace("ORDER:PAID", phone);
    repos(&[
        (
            "acme/bistro-server",
            &[
                ("src/names.ts", NAMES),
                ("src/queues.ts", QUEUES),
                ("src/worker.ts", WORKER),
                ("src/inngest.ts", &inngest),
                ("src/server.ts", &server),
                ("src/kitchen.ts", KITCHEN),
            ],
        ),
        (
            "acme/bistro-web",
            &[("src/screen.ts", &screen), ("src/phone.ts", &phone)],
        ),
    ])
}

#[test]
fn the_correct_app_has_no_difference_and_nothing_is_left_open() {
    let seen = app("send-receipt", "order/closed", "order_paid", "order:paid");
    seen.is_right();
    let met = seen.found.outcomes.iter().filter(|o| **o == Outcome::Met);
    assert_eq!(met.count(), 16);
}

#[test]
fn one_fault_in_each_library_is_found_with_both_its_places() {
    let seen = app("send-reciept", "order/close", "order_payed", "order:payed");
    let mut expected: Vec<String> = [
        (
            "src/inngest.ts:13 Sends mail#send-reciept",
            "src/worker.ts:4 Receives mail#send-receipt",
        ),
        (
            "src/server.ts:15 Sends order/close",
            "src/inngest.ts:7 Receives order/closed",
        ),
        (
            "src/server.ts:11 Sends kitchen#order_paid",
            "src/screen.ts:3 Receives kitchen#order_payed",
        ),
        (
            "src/server.ts:10 Sends /#order:paid",
            "src/phone.ts:4 Receives /#order:payed",
        ),
    ]
    .iter()
    .flat_map(|(sent, received)| linked("Spelling", sent, received))
    .collect();
    expected.sort();
    assert_eq!(seen.differences(), expected);
    assert!(seen.found.differences.iter().all(Difference::is_held));
    assert_eq!(seen.not_compared(), Vec::<String>::new());
}

/// The same code gives the same lists in the same order, whatever order a map has.
#[test]
fn two_runs_give_the_same() {
    let run = || app("send-reciept", "order/close", "order_payed", "order:payed");
    let first = run();
    for _ in 0..5 {
        let next = run();
        assert_eq!(next.lists, first.lists);
        assert_eq!(next.found, first.found);
    }
}
