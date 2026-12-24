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
    let mut files = vec![QUEUE, SENDER, ("jobs/worker.ts", &worker)];
    if body.contains("JOBS") {
        files.push(NAMES);
    }
    repo(&files)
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
        with(body).is_not_compared(
            "app/order.ts:3 Sends mail#send-receipt",
            "which jobs this worker takes",
        );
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
        repo(&[QUEUE, SENDER, ("jobs/worker.ts", &worker)]).differences(),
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
        "which jobs this worker takes",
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
    // Another language. A class with a decorator is read.
    let nest = "import { Processor, WorkerHost } from \"@nestjs/bullmq\";\n@Processor(\"stock\")\nexport class Stock extends WorkerHost {\n  async process(job) { await count(); }\n}\n";
    let python = "from bullmq import Worker\nWorker(\"stock\", process)\n";
    let more = "import { Queue } from \"bullmq\";\nnew Queue(\"stock\").add(\"count\", {});\n";
    let two = worker("  await receipt(job.data);");
    let with = |stock: (&str, &str)| {
        repo(&[
            QUEUE,
            NAMES,
            SENDER,
            ("jobs/worker.ts", &two),
            ("app/s.ts", more),
            stock,
        ])
    };
    with(("jobs/stock.ts", nest)).is_right();
    with(("jobs/stock.py", python))
        .is_not_compared("app/s.ts:2 Sends stock#count", "jobs/stock.py");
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

const TWO: &str = "import { Queue } from \"bullmq\";\nnew Queue(\"mail\").add(\"welcome\", {});\nnew Queue(\"stock\").add(\"count\", {});\n";

/// The queues are names from a setting there, so that only the use of the package can tell.
#[test]
fn a_use_of_the_package_that_is_not_followed_leaves_its_jobs_open() {
    let stock = "import { Worker } from \"bullmq\";\nnew Worker(\"stock\", async (job) => { await count(job.data); });\n";
    assert_eq!(
        repo(&[("a.ts", TWO), ("s.ts", stock)]).differences(),
        ["NobodyReceives: a.ts:2 Sends mail#welcome"]
    );
    for text in [
        "import { Worker as BullWorker } from \"bullmq\";\nexport class Base extends BullWorker { constructor(name) { super(name, (job) => this.go(job)); } }\n",
        "import * as bullmq from \"bullmq\";\nexport class Base extends bullmq.Worker {}\n",
        "const bullmq = require(\"bullmq\");\nclass Base extends bullmq.Worker {}\n",
        "import { WorkerPro } from \"@taskforcesh/bullmq-pro\";\nnew WorkerPro(NAME, run);\n",
        "import { Processor } from \"@nestjs/bullmq\";\n@Processor(NAME)\nclass Mail {}\n",
        "import { Worker } from \"bullmq\";\nstart(Worker, NAME, run);\n",
        "import * as bullmq from \"bullmq\";\nstart(bullmq);\n",
        "import { Worker } from \"bullmq\";\nconst all = { Worker };\nnew all[kind](NAME, run);\n",
        "import(\"bullmq\").then(({ Worker }) => new Worker(NAME, run));\n",
    ] {
        repo(&[("a.ts", TWO), ("s.ts", stock), ("b.ts", text)])
            .is_not_compared("a.ts:2 Sends mail#welcome", "b.ts");
    }
    // Followed, a type, or nothing that takes a job.
    for text in [
        "import { Job, Worker } from \"bullmq\";\nexport let w: Worker;\nexport const f = (job: Job) => job.data;\n",
        "import type { WorkerPro } from \"@taskforcesh/bullmq-pro\";\nexport let w: WorkerPro;\n",
        "import { QueueEvents, UnrecoverableError } from \"bullmq\";\nnew QueueEvents(\"mail\").on(\"completed\", log);\nexport const f = (e) => { if (e instanceof UnrecoverableError) throw new UnrecoverableError(\"no\"); };\n",
        "import { Worker as W } from \"bullmq\";\nconst Mine = W;\nnew Mine(\"other\", async (job) => { await go(job.data); });\n",
    ] {
        let seen = repo(&[("a.ts", TWO), ("s.ts", stock), ("b.ts", text)]);
        let found = seen.differences();
        assert!(
            found.contains(&"NobodyReceives: a.ts:2 Sends mail#welcome".to_string()),
            "{text}{found:?} {:?}",
            seen.not_compared()
        );
    }
}

/// Jobs that failed are put aside for a person, and nobody reads that queue.
#[test]
fn a_queue_that_only_gets_jobs_that_failed_needs_no_worker() {
    let with = |body: &str| {
        let text = format!("import {{ Queue, Worker }} from \"bullmq\";\nconst dead = new Queue(\"aside\");\nnew Queue(\"mail\").add(\"welcome\", {{}});\n{body}\n");
        repo(&[("a.ts", &text)])
    };
    for body in [
        "const w = new Worker(\"mail\", async (job) => { await send(job.data); });\nw.on(\"failed\", putAside);\nasync function putAside(job) { await dead.add(\"job\", job.data); }",
        "const w = new Worker(\"mail\", async (job) => { await send(job.data); });\nw.on(\"failed\", (job) => putAside(job));\nconst putAside = async (job) => { await dead.add(\"job\", job.data); };",
        "new Worker(\"mail\", async (job) => { try { await send(job.data); } catch (e) { await dead.add(\"job\", job.data); throw e; } });",
        "new Worker(\"mail\", async (job) => { try { await send(job.data); } catch (e) { await putAside(\"job\", job); } });\nconst putAside = (name, job) => dead.add(name, job.data);",
        "new Worker(\"mail\", async (job) => { await send(job.data).catch(() => dead.add(\"job\", job.data)); });",
    ] {
        let seen = with(body);
        assert_eq!(seen.differences(), Vec::<String>::new(), "{body}");
        let all = seen.not_compared();
        assert!(all.iter().any(|l| l.contains("aside#job") && l.contains("failed")), "{all:?}");
    }
    // Other jobs go there too, or somebody reads it and knows no such job.
    let worker = "new Worker(\"mail\", async (job) => { try { await send(job.data); } catch (e) { await dead.add(\"job\", job.data); } });";
    let seen = with(&format!("{worker}\ndead.add(\"report\", {{}});"));
    assert_eq!(seen.differences().len(), 2);
    let seen = with(&format!("{worker}\nnew Worker(\"aside\", async (job) => {{ if (job.name === \"jop\") await look(job); }});"));
    assert_eq!(seen.differences().len(), 2);
    let seen = with("new Worker(\"mail\", async (job) => { await send(job.data); await dead.add(\"job\", {}); });");
    assert_eq!(seen.differences().len(), 1);
}

#[test]
fn a_table_that_gets_more_later_takes_names_that_nobody_can_tell() {
    for more in [
        "handlers.receipt = sendReceipt;",
        "handlers[kind] = sendReceipt;",
        "Object.assign(handlers, more());",
        "register(handlers);",
    ] {
        let text = format!("import {{ Queue, Worker }} from \"bullmq\";\nconst handlers = {{ welcome: send }};\n{more}\nnew Worker(\"mail\", async (job) => {{ const run = handlers[job.name]; if (!run) throw new Error(\"no\"); await run(job.data); }});\nnew Queue(\"mail\").add(\"receipt\", {{}});\n");
        assert_eq!(
            repo(&[("a.ts", &text)]).differences(),
            Vec::<String>::new(),
            "{more}"
        );
    }
}

/// `log` of something that keeps a history is work. That of a logger isn't.
#[test]
fn a_method_with_the_name_of_a_logger_is_followed() {
    let with = |rest: &str, more: &str| {
        let text = format!("import {{ Queue, Worker }} from \"bullmq\";\n{more}\nnew Worker(\"audit\", async (job) => {{ switch (job.name) {{ case \"login\": await mark(job.data); break; default: {rest} }} }});\nconst q = new Queue(\"audit\");\nq.add(\"login\", {{}});\nq.add(\"export\", {{}});\n");
        repo(&[("a.ts", &text)]).differences().len()
    };
    let own = "const history = { async log(name, data) { await db.insert(name, data); } };";
    assert_eq!(with("await history.log(job.name, job.data);", own), 0);
    let package = "import { audit } from \"some-package\";";
    assert_eq!(with("await audit.log(job.name, job.data);", package), 0);
    assert_eq!(with("return audit.log(job.name, job.data);", package), 0);
    assert_eq!(with("console.warn(\"unknown\", job.name);", ""), 1);
    let logger = "import pino from \"pino\";\nconst logger = pino();";
    assert_eq!(with("logger.warn(\"unknown\", job.name);", logger), 1);
    let own = "const logger = { warn(...all) { console.warn(...all); } };";
    assert_eq!(with("logger.warn(\"unknown\", job.name);", own), 1);
}

/// It never looks at the name of the job, so it takes every job, also when it waits for something
/// first.
#[test]
fn a_worker_that_waits_for_a_result_takes_every_job() {
    let every = ["jobs/worker.ts:3 Receives mail#*"];
    let receives = |body: &str| {
        let mut ends = with(body).ends("BullMQ");
        ends.retain(|end| end.contains("Receives"));
        ends
    };
    for body in [
        "  const user = await load(job.data.id);",
        "  const user = await load(job.data.id);\n  if (!user) return;\n  await send(user.email);",
        "  const { id } = job.data;\n  const [a, b] = await Promise.all([load(id), other(id)]);\n  await send(a, b);",
        "  console.log(`start ${job.name}`);\n  const user = await db.user.findUnique({ where: { id: job.data.id } });\n  if (!user) throw new Error(`no user for ${job.name}`);\n  await send(user.email);",
    ] {
        assert_eq!(receives(body), every, "{body}");
        with(body).is_right();
    }
    // The name goes somewhere, or is told apart after the wait: that may be the work itself.
    for body in [
        "  const run = await find(job.name);\n  if (!run) return;\n  await run(job.data);",
        "  const user = await load(job.data.id);\n  if (job.name === \"send-receipt\") await send(user);",
        "  const done = table[job.name](job.data);\n  return done;",
        "  const run = table[job.name];\n  const done = run(job.data);\n  return done;",
        "  const known = names.has(job.name);\n  const user = await load(job.data.id);\n  if (known) await send(user);",
        "  const user = await load(job.data.id, job.name);\n  if (user) await send(user);",
    ] {
        assert_eq!(receives(body), ["jobs/worker.ts:3 Receives mail#{}"], "{body}");
        // It isn't true that a name is put together there.
        let seen = with(body);
        seen.is_not_compared("jobs/worker.ts:3", "which jobs this worker takes");
        seen.is_not_compared("app/order.ts:3", "which jobs this worker takes");
    }
}
