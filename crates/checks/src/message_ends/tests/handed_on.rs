//! One function gets several queues, channels or connections. Which message goes on which of them
//! only its callers know, so nothing is made up from all pairs.

use super::repo;

/// Each is correct. All pairs of channel and name would give differences.
#[test]
fn a_function_that_gets_several_channels_gives_no_pairs_that_nobody_wrote() {
    let bullmq = "import { Queue, Worker } from \"bullmq\";\nconst mail = new Queue(\"mail\");\nconst stock = new Queue(\"stock\");\nnew Worker(\"mail\", async (job) => { if (job.name === \"welcome\") await a(); });\nnew Worker(\"stock\", async (job) => { if (job.name === \"count\") await b(); });\n";
    let supabase = "import { createClient } from \"@supabase/supabase-js\";\nconst db = createClient(a, b);\nconst mail = db.channel(\"mail\");\nconst stock = db.channel(\"stock\");\nmail.on(\"broadcast\", { event: \"welcome\" }, go);\nstock.on(\"broadcast\", { event: \"count\" }, go);\n";
    let socket = "import { Server } from \"socket.io\";\nconst io = new Server(h);\nconst mail = io.of(\"/mail\");\nconst stock = io.of(\"/stock\");\n";
    let app = "import { io } from \"socket.io-client\";\nio(\"/mail\").on(\"welcome\", go);\nio(\"/stock\").on(\"count\", go);\n";
    let sends = [
        (bullmq, "add(name, {})"),
        (
            supabase,
            "send({ type: \"broadcast\", event: name, payload: 1 })",
        ),
        (socket, "emit(name, 1)"),
    ];
    for (library, send) in sends {
        let function = format!("{library}const tell = (to, name) => to.{send};\ntell(mail, \"welcome\");\ntell(stock, \"count\");\n");
        let class = format!("{library}class Out {{\n  constructor(to) {{ this.to = to; }}\n  tell(name) {{ this.to.{send}; }}\n}}\nnew Out(mail).tell(\"welcome\");\nnew Out(stock).tell(\"count\");\n");
        let methods = format!("{library}class Out {{\n  constructor(to) {{ this.to = to; }}\n  welcome() {{ this.to.{}; }}\n  count() {{ this.to.{}; }}\n}}\nnew Out(mail).welcome();\nnew Out(stock).count();\n", send.replace("name", "\"welcome\""), send.replace("name", "\"count\""));
        for text in [function, class, methods] {
            let seen = repo(&[("server/a.ts", &text), ("web/a.ts", app)]);
            assert_eq!(seen.differences(), Vec::<String>::new(), "{text}");
        }
    }
}

/// One channel after all, however many hands it goes through.
#[test]
fn a_function_that_gets_one_channel_is_still_compared() {
    let text = "import { Queue, Worker } from \"bullmq\";\nconst mail = new Queue(\"mail\");\nconst tell = (to, name) => to.add(name, {});\ntell(mail, \"welcome\");\ntell(mail, \"by\");\nnew Worker(\"mail\", async (job) => { if (job.name === \"welcome\") await a(); });\n";
    assert_eq!(
        repo(&[("a.ts", text)]).differences(),
        ["NobodyReceives: a.ts:5 Sends mail#by"]
    );
}
