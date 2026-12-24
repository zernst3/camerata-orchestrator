//! BullMQ: jobs that are added to a queue and the workers that take them out.

use super::{linked, repo, Seen};

const QUEUE: (&str, &str) = (
    "jobs/queue.ts",
    "import { Queue } from \"bullmq\";\nexport const mail = new Queue(\"mail\", { connection });\n",
);
const SENDER: (&str, &str) = (
    "app/order.ts",
    "import { mail } from \"../jobs/queue\";\nexport async function paid(order) {\n  await mail.add(\"send-receipt\", { id: order.id });\n}\n",
);

/// A worker that tells its jobs apart, and does nothing with one it doesn't know.
fn worker(body: &str) -> String {
    format!("import {{ Worker }} from \"bullmq\";\nimport {{ JOBS }} from \"./names\";\nnew Worker(\"mail\", async (job) => {{\n{body}\n}}, {{ connection }});\n")
}

const NAMES: (&str, &str) = (
    "jobs/names.ts",
    "export const JOBS = { receipt: \"send-receipt\", welcome: \"welcome\" } as const;\n",
);

fn with(body: &str) -> Seen {
    let worker = worker(body);
    repo(&[QUEUE, NAMES, SENDER, ("jobs/worker.ts", &worker)])
}

#[test]
fn a_misspelled_job_is_found_however_the_worker_tells_its_jobs_apart() {
    for body in [
        "  switch (job.name) {\n    case \"NAME\":\n      return receipt(job.data);\n    default:\n      throw new Error(`unknown job ${job.name}`);\n  }",
        "  switch (job.name) {\n    case \"NAME\": {\n      await receipt(job.data);\n      break;\n    }\n  }",
        "  if (job.name === \"NAME\") {\n    await receipt(job.data);\n  } else {\n    console.warn(\"unknown job\", job.name);\n  }",
        "  if (job.name !== \"NAME\") return;\n  await receipt(job.data);",
        "  const { name, data } = job;\n  if (name === \"NAME\") await receipt(data);",
        "  const run = { \"NAME\": receipt }[job.name];\n  if (!run) throw new Error(\"unknown\");\n  await run(job.data);",
        "  const handlers = { \"NAME\": receipt };\n  return handlers[job.name](job.data);",
        "  const handlers = { \"NAME\": receipt };\n  await handlers[job.name]?.(job);",
        "  const { id } = job.data;\n  const start = Date.now();\n  if (!id) return;\n  try {\n    if (job.name === \"NAME\") await receipt(id);\n  } catch (e) {\n    logger.error(e);\n    throw e;\n  }",
        "  if ([\"NAME\"].includes(job.name)) {\n    await receipt(job.data);\n  }",
        "  return handle(job);\n  async function handle(j) {\n    if (j.name === \"NAME\") await receipt(j.data);\n  }",
    ] {
        with(&body.replace("NAME", "send-receipt")).is_right();
        let wrong = with(&body.replace("NAME", "send-reciept"));
        let places: Vec<String> = wrong.ends("BullMQ");
        let received: Vec<&String> = places.iter().filter(|p| p.contains("Receives")).collect();
        assert_eq!(received.len(), 1, "{body}: {places:?}");
        assert_eq!(
            wrong.differences(),
            linked(
                "Spelling",
                "app/order.ts:3 Sends mail#send-receipt",
                received[0]
            ),
            "{body}"
        );
    }
}

#[test]
fn a_worker_that_works_for_every_name_receives_them_all() {
    for body in [
        "  await receipt(job.data);",
        "  switch (job.name) {\n    case \"welcome\":\n      return welcome(job.data);\n    default:\n      return receipt(job.data);\n  }",
        "  if (job.name === \"welcome\") return welcome(job.data);\n  await receipt(job.data);",
        "  const run = { welcome }[job.name] ?? receipt;\n  await run(job.data);",
        "  console.log(job.name);\n  await receipt(job.data);",
    ] {
        assert_eq!(with(body).differences(), Vec::<String>::new(), "{body}");
        let ends = with(body).ends("BullMQ");
        assert!(ends.contains(&"jobs/worker.ts:3 Receives mail#*".to_string()), "{body}: {ends:?}");
    }
}

#[test]
fn a_worker_that_tells_its_jobs_apart_in_a_way_that_is_not_followed_is_not_compared() {
    for body in [
        "  const kind = job.name.split(\":\")[0];\n  if (kind === \"mail\") await receipt(job.data);",
        "  if (isKnown(job.name)) await receipt(job.data);",
        "  await handlers.get(job.name)(job.data);",
        "  switch (true) {\n    case matches(job.name): return receipt(job.data);\n  }",
        "  const run = { ...others }[job.name];\n  if (run) await run(job.data);",
        "  await dispatch(job);",
        // It may be the work itself, or only what the work needs.
        "  const made = await report(job.data);\n  if (job.name === \"report-and-send\") await send(made);",
    ] {
        with(body).is_not_compared("app/order.ts:3 Sends mail#send-receipt", "at run time could fit");
    }
}

#[test]
fn a_queue_without_a_worker_is_found_beside_one_that_has_one() {
    let more = "import { Queue } from \"bullmq\";\nconst stock = new Queue(\"stock\");\nstock.add(\"count\", {});\n";
    let worker = worker("  await receipt(job.data);");
    let files = [
        QUEUE,
        NAMES,
        SENDER,
        ("jobs/worker.ts", worker.as_str()),
        ("app/stock.ts", more),
    ];
    assert_eq!(
        repo(&files).differences(),
        ["NobodyReceives: app/stock.ts:3 Sends stock#count"]
    );
    let two = "import { Worker } from \"bullmq\";\nnew Worker(\"stock\", async () => { await count(); });\n";
    let mut all = files.to_vec();
    all.push(("jobs/stock.ts", two));
    repo(&all).is_right();
}

#[test]
fn a_job_that_nothing_adds_and_a_worker_of_another_queue_are_found() {
    let seen = with("  switch (job.name) {\n    case \"send-receipt\": return receipt(job.data);\n    case \"remind-guest\": return remind(job.data);\n  }");
    assert_eq!(
        seen.differences(),
        ["NobodySends: jobs/worker.ts:6 Receives mail#remind-guest"]
    );
    let worker = worker("  await receipt(job.data);").replace("\"mail\"", "\"mails\"");
    assert_eq!(
        repo(&[QUEUE, NAMES, SENDER, ("jobs/worker.ts", &worker)]).differences(),
        linked(
            "Spelling",
            "app/order.ts:3 Sends mail#send-receipt",
            "jobs/worker.ts:3 Receives mails#*"
        )
    );
}

#[test]
fn correct_code_is_silent_however_it_is_written() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "names from constants",
            "import { mail } from \"../jobs/queue\";\nimport { JOBS } from \"../jobs/names\";\nmail.add(JOBS.receipt, {});\nmail.add(JOBS.welcome, {});\n",
            "  switch (job.name) {\n    case JOBS.receipt: return receipt(job.data);\n    case JOBS.welcome: return welcome(job.data);\n  }",
        ),
        (
            "many at once",
            "import { mail } from \"../jobs/queue\";\nawait mail.addBulk(users.map((u) => ({ name: \"welcome\", data: u })));\nawait mail.addBulk([{ name: \"send-receipt\", data: {} }]);\n",
            "  if (job.name === \"welcome\") return welcome(job.data);\n  if (job.name === \"send-receipt\") return receipt(job.data);",
        ),
        (
            "a schedule: the job is named, or has the name of the schedule",
            "import { mail } from \"../jobs/queue\";\nawait mail.upsertJobScheduler(\"nightly\", { pattern: \"0 3 * * *\" });\nawait mail.upsertJobScheduler(\"hourly\", { every: 1000 }, { name: \"welcome\", data: {} });\n",
            "  switch (job.name) {\n    case \"nightly\": return receipt(job.data);\n    case \"welcome\": return welcome(job.data);\n  }",
        ),
        (
            "a flow of jobs",
            "import { FlowProducer } from \"bullmq\";\nconst flow = new FlowProducer({ connection });\nawait flow.add({ name: \"welcome\", queueName: \"mail\", children: [{ name: \"send-receipt\", queueName: \"mail\", data: {} }] });\n",
            "  switch (job.name) {\n    case \"welcome\": return welcome(job.data);\n    case \"send-receipt\": return receipt(job.data);\n  }",
        ),
        (
            "an old name beside the new one",
            "import { mail } from \"../jobs/queue\";\nmail.add(\"send-receipt\", {});\n",
            "  switch (job.name) {\n    case \"receipt\":\n    case \"send-receipt\":\n      return receipt(job.data);\n  }",
        ),
        (
            "an old name in one condition with the new one",
            "import { mail } from \"../jobs/queue\";\nmail.add(\"send-receipt\", {});\n",
            "  if (job.name === \"receipt\" || job.name === \"send-receipt\") await receipt(job.data);",
        ),
        (
            "a helper that adds",
            "import { mail } from \"../jobs/queue\";\nconst add = (name, data) => mail.add(name, data, { attempts: 3 });\nadd(\"send-receipt\", {});\n",
            "  if (job.name === \"send-receipt\") await receipt(job.data);",
        ),
        (
            "the queue gives the worker its name",
            "import { mail } from \"../jobs/queue\";\nimport { Worker } from \"bullmq\";\nmail.add(\"later\", {});\nnew Worker(mail.name, async (job) => { await receipt(job.data); });\n",
            "  if (job.name === \"later\") await receipt(job.data);",
        ),
    ];
    for (what, app, body) in cases {
        println!("{what}");
        let worker = worker(body);
        repo(&[QUEUE, NAMES, ("app/a.ts", app), ("jobs/worker.ts", &worker)]).is_right();
    }
}

#[test]
fn a_helper_that_makes_queues_keeps_each_with_its_own_jobs() {
    let helper = "import { Queue, Worker } from \"bullmq\";\nexport const queue = (name) => new Queue(name, { connection });\nexport const work = (name, run) => new Worker(name, run, { connection });\n";
    let app = |job: &str| {
        format!("import {{ queue, work }} from \"../jobs/helper\";\nconst mail = queue(\"mail\");\nconst stock = queue(\"stock\");\nmail.add(\"welcome\", {{}});\nstock.add(\"{job}\", {{}});\nwork(\"mail\", async (job) => {{ if (job.name === \"welcome\") await welcome(); }});\nwork(\"stock\", async (job) => {{ if (job.name === \"count\") await count(); }});\n")
    };
    let with = |job: &str| repo(&[("jobs/helper.ts", helper), ("app/a.ts", &app(job))]);
    with("count").is_right();
    assert_eq!(
        with("cuont").differences(),
        linked(
            "Spelling",
            "app/a.ts:5 Sends stock#cuont",
            "app/a.ts:7 Receives stock#count"
        )
    );
}

#[test]
fn what_the_code_does_not_show_is_not_compared() {
    // The worker is a file of its own that BullMQ starts.
    let file = "import { Worker } from \"bullmq\";\nnew Worker(\"mail\", new URL(\"./run.js\", import.meta.url));\n";
    repo(&[QUEUE, SENDER, ("jobs/worker.ts", file)]).is_not_compared(
        "app/order.ts:3 Sends mail#send-receipt",
        "at run time could fit",
    );
    // No worker anywhere.
    repo(&[QUEUE, SENDER]).is_not_compared("app/order.ts:3 Sends", "no other side");
    // Queues out of a table.
    let table = "import { queues } from \"./ctx\";\nqueues[kind].add(\"remind-guest\", {});\n";
    let body = "  switch (job.name) {\n    case \"send-receipt\": return receipt(job.data);\n    case \"remind-guest\": return remind(job.data);\n  }";
    let one = worker(body);
    repo(&[
        QUEUE,
        NAMES,
        SENDER,
        ("jobs/worker.ts", &one),
        ("app/t.ts", table),
    ])
    .is_not_compared(
        "jobs/worker.ts:6 Receives mail#remind-guest",
        "at run time could fit",
    );
    // Other languages, and workers that are classes with a decorator.
    let nest = "import { Processor, WorkerHost } from \"@nestjs/bullmq\";\n@Processor(\"stock\")\nexport class Stock extends WorkerHost {\n  async process(job) { await count(); }\n}\n";
    let python = "from bullmq import Worker\nWorker(\"stock\", process)\n";
    let more = "import { Queue } from \"bullmq\";\nnew Queue(\"stock\").add(\"count\", {});\n";
    let two = worker("  await receipt(job.data);");
    for (path, text) in [("jobs/stock.ts", nest), ("jobs/stock.py", python)] {
        repo(&[
            QUEUE,
            NAMES,
            SENDER,
            ("jobs/worker.ts", &two),
            ("app/s.ts", more),
            (path, text),
        ])
        .is_not_compared("app/s.ts:2 Sends stock#count", path);
    }
    // Jobs that failed, put aside for a person.
    let dead = "import { Queue, Worker } from \"bullmq\";\nconst dead = new Queue(\"mail-dead\");\nconst w = new Worker(\"mail\", async (job) => { await receipt(job.data); });\nw.on(\"failed\", async (job) => { await dead.add(\"failed\", job.data); });\n";
    repo(&[QUEUE, SENDER, ("jobs/worker.ts", dead)])
        .is_not_compared("jobs/worker.ts:4 Sends mail-dead#failed", "failed");
}

#[test]
fn the_add_of_something_else_is_no_job() {
    let set = "const seen = new Set();\nseen.add(\"a\", 1);\ncart.add(\"b\");\n";
    let one = worker("  await receipt(job.data);");
    let seen = repo(&[
        QUEUE,
        NAMES,
        SENDER,
        ("jobs/worker.ts", &one),
        ("app/x.ts", set),
    ]);
    assert_eq!(
        seen.ends("BullMQ"),
        [
            "app/order.ts:3 Sends mail#send-receipt",
            "jobs/worker.ts:3 Receives mail#*"
        ]
    );
}

/// More ways to write a worker, and what it takes.
#[test]
fn what_a_worker_takes() {
    let every = &["*"][..];
    let unknown = &["{}"][..];
    for (body, takes) in [
        // The rest is real work.
        ("  switch (job.name) {\n    case \"a\": await a(); break;\n    case \"b\": return b();\n  }\n  await always(job.data);", every),
        ("  switch (job.name) {\n    case \"a\": return a();\n    case \"b\": return b();\n  }\n  throw new Error(\"unknown\");", &["a", "b"]),
        // The default runs into the next case.
        ("  switch (job.name) {\n    default:\n    case \"a\": return a();\n  }", every),
        ("  await job.updateProgress(10);\n  if (job.name === \"a\") await a();\n  await job.updateProgress(100);", &["a"]),
        ("  if (!job.name) return;\n  if (job.name === \"a\") await a();", &["a"]),
        ("  if (job.name !== \"a\" && job.name !== \"b\") return;\n  await work(job.data);", &["a", "b"]),
        ("  if (job.name === \"a\" && job.data.ok) await a();\n  else await other();", every),
        ("  if (job.data.ok && job.name === \"a\") await a();", &["a"]),
        ("  if (job.data.ok) await a();", every),
        ("  if (job.name.startsWith(\"mail:\")) await a();", &["mail:*"]),
        ("  if (/^mail/.test(job.name)) await a();", unknown),
        ("  return job.name === \"a\" ? a() : null;", &["a"]),
        ("  return job.name === \"a\" ? a() : b();", every),
        ("  job.name === \"a\" && (await a());", &["a"]),
        ("  if (!(job.name in table)) return;\n  await table[job.name](job.data);", unknown),
        ("  for (const x of job.data.list) {\n    if (job.name === \"a\") await a(x);\n  }", &["a"]),
        ("  for (const x of job.data.list) await a(x);", every),
        ("  try {\n    if (job.name === \"a\") await a();\n  } finally {\n    await close();\n  }", every),
        ("  if (job.name === KIND) await a();", unknown),
        ("  let run;\n  if (job.name === \"a\") run = a;\n  if (!run) return;\n  await run();", &["a"]),
        ("  let run = b;\n  if (job.name === \"a\") run = a;\n  await run();", every),
        ("  await a(job.name, job.data);", unknown),
        ("  return new Promise((done) => { a(job.data, done); });", every),
        ("  with (job) { a(); }", unknown),
        ("  const { name: kind } = job;\n  switch (kind) { case \"a\": return a(); }", &["a"]),
        ("  const { data, ...rest } = job;\n  if (rest.name === \"a\") await a(data);", &["a"]),
        ("  const name = job.name as Kind;\n  if (name === \"a\") await a();", &["a"]),
        ("", every),
    ] {
        let ends = with(body).ends("BullMQ");
        let found: Vec<&str> = ends
            .iter()
            .filter(|end| end.contains("Receives"))
            .filter_map(|end| end.split_once('#').map(|(_, name)| name))
            .collect();
        let mut found = found;
        found.sort_unstable();
        found.dedup();
        assert_eq!(found, takes, "{body}");
    }
}
