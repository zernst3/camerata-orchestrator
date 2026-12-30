//! What a job of BullMQ holds: its `data` against what the worker reads of it.

use super::{repo, Seen};

fn seen(add: &str, work: &str) -> Seen {
    let send = format!("import {{ Queue, FlowProducer }} from \"bullmq\";\nconst mail = new Queue(\"mail\");\nconst flow = new FlowProducer();\nexport const go = (to: string) => {{ {add} }};\n");
    let worker = format!("import {{ Worker, Job }} from \"bullmq\";\n{work}\n");
    repo(&[("src/send.ts", &send), ("src/work.ts", &worker)])
}

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

const ADDS: &[&str] = &[
    "mail.add(\"hello\", { to, lines: [1] });",
    "const data = { to, lines: [1] };\n  mail.add(\"hello\", data, { delay: 5 });",
    "mail.addBulk([{ name: \"hello\", data: { to, lines: [1] } }]);",
    "mail.upsertJobScheduler(\"daily\", { every: 5 }, { name: \"hello\", data: { to, lines: [1] } });",
    "flow.add({ name: \"hello\", queueName: \"mail\", data: { to, lines: [1] } });",
];

const WORKERS: &[&str] = &[
    "new Worker(\"mail\", async (job) => { send(job.data.to, job.data.lines.length); });",
    "new Worker(\"mail\", async ({ data }) => { send(data.to, data.lines.length); });",
    "new Worker(\"mail\", async (job) => { const { to, lines } = job.data; send(to, lines.length); });",
    "new Worker(\"mail\", async (job) => { if (job.name === \"hello\") send(job.data.to, job.data.lines.length); });",
    "new Worker(\"mail\", async (job) => { switch (job.name) { case \"hello\": return send(job.data.to, job.data.lines.length); } });",
    "const work = (job: Job) => hello(job);\nfunction hello(job: Job) { send(job.data.to, job.data.lines.length); }\nnew Worker(\"mail\", work);",
];

#[test]
fn the_data_of_a_job_is_compared() {
    for add in ADDS {
        for work in WORKERS {
            println!("{add}\n{work}");
            let right = seen(add, work);
            assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
            assert_eq!(lines(&right).len(), 1, "{:#?}", lines(&right));
            let other = seen(&add.replace("lines:", "rows:"), work);
            assert_eq!(other.found.differences.len(), 1, "{:#?}", lines(&other));
            assert!(
                lines(&other).concat().contains("`lines` is read"),
                "{:#?}",
                lines(&other)
            );
        }
    }
}

/// Jobs of several names, each with its own data.
#[test]
fn each_name_has_its_own_data() {
    let add = "mail.add(\"hello\", { to });\n  mail.add(\"bill\", { order: 1 });";
    let work = "new Worker(\"mail\", async (job) => { if (job.name === \"hello\") return send(job.data.to.trim()); if (job.name === \"bill\") pay(job.data.order.toFixed()); });";
    let right = seen(add, work);
    assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
    let other = seen(&add.replace("order:", "orderId:"), work);
    assert_eq!(other.found.differences.len(), 1, "{:#?}", lines(&other));
    // The worker takes both, and looks at the data itself.
    let work = "new Worker(\"mail\", async (job) => { if (job.data.to) send(job.data.to.trim()); else pay(job.data.order); });";
    let right = seen(add, work);
    assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
}

#[test]
fn a_job_that_is_not_shown() {
    let work = WORKERS[0];
    for add in [
        "mail.add(\"hello\", { ...more(), rows: [1] });",
        "mail.add(\"hello\", build(to));",
    ] {
        let found = seen(add, work);
        assert!(found.found.differences.is_empty(), "{:#?}", lines(&found));
        assert!(lines(&found).len() > 1, "{:#?}", lines(&found));
    }
    // The worker hands the job on.
    for work in [
        "new Worker(\"mail\", async (job) => { await elsewhere(job.data); });",
        "new Worker(\"mail\", async (job) => { await elsewhere(job); });",
        "new Worker(\"mail\", async (job) => { if (job.name === \"hello\") await elsewhere(job.data); });",
    ] {
        println!("{work}");
        let found = seen(&ADDS[0].replace("lines:", "rows:"), work);
        assert!(found.found.differences.is_empty(), "{:#?}", lines(&found));
        assert!(lines(&found).len() > 1, "{:#?}", lines(&found));
    }
}

/// What the job has beside its data belongs to the library, and a type says what may be missing.
#[test]
fn what_is_no_data() {
    let work = "interface Mail { to: string; copy?: string }\nnew Worker(\"mail\", async (job: Job<Mail>) => { log(job.id, job.attemptsMade, job.opts.delay); send(job.data.to, job.data.copy); await job.updateProgress(5); });";
    let right = seen("mail.add(\"hello\", { to });", work);
    assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
}
