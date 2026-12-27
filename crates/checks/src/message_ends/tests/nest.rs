//! BullMQ in NestJS: a module registers a queue, a constructor is handed it, and a class works
//! for it.

use super::{repo, Seen};

const MODULE: &str = "import { Module } from \"@nestjs/common\";\nimport { BullModule } from \"@nestjs/bullmq\";\n@Module({ imports: [BullModule.forRoot({ connection }), BullModule.registerQueue({ name: \"mail\" })] })\nexport class MailModule {}\n";
const SERVICE: &str = "import { InjectQueue } from \"@nestjs/bullmq\";\nimport { Queue } from \"bullmq\";\n@Injectable()\nexport class Mails {\n  constructor(@InjectQueue(\"mail\") private readonly mail: Queue, private readonly db: Db) {}\n  async welcome(to: string) {\n    await this.mail.add(\"welcome\", { to });\n  }\n}\n";
const PROCESSOR: &str = "import { OnWorkerEvent, Processor, WorkerHost } from \"@nestjs/bullmq\";\n@Processor(\"mail\")\nexport class MailProcessor extends WorkerHost {\n  async process(job) {\n    switch (job.name) {\n      case \"welcome\": return send(job.data.to);\n    }\n  }\n  @OnWorkerEvent(\"failed\")\n  onFailed(job, error) { this.log.error(error.message); }\n}\n";

fn app(module: &str, service: &str, processor: &str) -> Seen {
    repo(&[
        ("src/mail.module.ts", module),
        ("src/mails.ts", service),
        ("src/mail.processor.ts", processor),
    ])
}

#[test]
fn a_queue_that_is_handed_in_and_its_processor_meet() {
    app(MODULE, SERVICE, PROCESSOR).is_right();
    let field = SERVICE
        .replace("constructor(@InjectQueue(\"mail\") private readonly mail: Queue, private readonly db: Db) {}", "@InjectQueue(\"mail\") private readonly mail: Queue;");
    app(MODULE, &field, PROCESSOR).is_right();
    let options = PROCESSOR.replace(
        "@Processor(\"mail\")",
        "@Processor({ name: \"mail\" }, { concurrency: 3 })",
    );
    app(MODULE, SERVICE, &options).is_right();
    let constant = |text: &str| {
        format!(
            "import {{ MAIL }} from \"./names\";\n{}",
            text.replace("\"mail\"", "MAIL")
        )
    };
    repo(&[
        ("src/names.ts", "export const MAIL = \"mail\";\n"),
        ("src/mail.module.ts", &constant(MODULE)),
        ("src/mails.ts", &constant(SERVICE)),
        ("src/mail.processor.ts", &constant(PROCESSOR)),
    ])
    .is_right();
    let every = PROCESSOR.replace(
        "switch (job.name) {\n      case \"welcome\": return send(job.data.to);\n    }",
        "const user = await load(job.data.id);\n    await send(user.email);",
    );
    app(MODULE, SERVICE, &every).is_right();
}

#[test]
fn a_job_without_a_case_in_the_processor_is_found() {
    let wrong = PROCESSOR.replace("\"welcome\"", "\"welcom\"");
    assert_eq!(
        app(MODULE, SERVICE, &wrong).differences(),
        super::linked(
            "Spelling",
            "src/mails.ts:7 Sends mail#welcome",
            "src/mail.processor.ts:6 Receives mail#welcom"
        )
    );
}

/// Without the module nobody knows what else belongs to this app.
#[test]
fn what_the_files_do_not_show_stays_open() {
    let more = "import { Queue, Worker } from \"bullmq\";\nnew Queue(\"stock\").add(\"count\", {});\nnew Worker(\"stock\", async (job) => { await count(job.data); });\n";
    let both = PROCESSOR.replace(
        "      case \"welcome\"",
        "      case \"welcome\": return a();\n      case \"late\"",
    );
    let seen = app(MODULE, SERVICE, &both);
    assert_eq!(
        seen.differences(),
        ["NobodySends: src/mail.processor.ts:7 Receives mail#late"]
    );
    for (module, service, processor, end) in [
        ("", SERVICE.to_string(), "", "src/mails.ts:7 Sends"),
        // The queue goes on to somebody else, who may send what nobody here sends.
        (
            MODULE,
            SERVICE.replace("{ to });", "{ to });\n    share(this.mail);"),
            &both,
            "src/mail.processor.ts:7 Receives mail#late",
        ),
        // Another class gets it too, by the name of the field.
        (
            MODULE,
            SERVICE.replace("private readonly mail", "readonly mail")
                + "export const send = (all: Mails, kind: string) => all.mail.add(kind, {});\n",
            &both,
            "src/mail.processor.ts:7 Receives mail#late",
        ),
        // Its name isn't shown.
        (MODULE, SERVICE.replace("\"mail\"", "process.env.QUEUE"), "", "src/mails.ts:7 Sends"),
        // Which jobs it takes is written in a way that is not followed.
        (MODULE, SERVICE.to_string(), "import { Processor } from \"@nestjs/bullmq\";\n@Processor(\"mail\")\nexport class P extends Base {}\n", "src/mails.ts:7 Sends"),
        // A file of its own works for the queue.
        (&MODULE.replace("{ name: \"mail\" }", "{ name: \"mail\", processors: [join(__dirname, \"p.js\")] }"), SERVICE.to_string(), "", "src/mails.ts:7 Sends"),
    ] {
        let seen = repo(&[
            ("src/mail.module.ts", module),
            ("src/mails.ts", &service),
            ("src/mail.processor.ts", processor),
            ("src/stock.ts", more),
        ]);
        println!("{module}{service}{processor}");
        seen.is_not_compared(end, "");
    }
}

/// `@OnWorkerEvent("failed")` is an error path like `worker.on("failed", ...)`.
#[test]
fn a_processor_may_put_jobs_that_failed_aside() {
    let module = MODULE.replace(
        "{ name: \"mail\" }",
        "{ name: \"mail\" }, { name: \"dead\" }",
    );
    let processor = PROCESSOR
        .replace("import {", "import { InjectQueue,")
        .replace("  async process", "  constructor(@InjectQueue(\"dead\") private dead: Queue) { super(); }\n  async process")
        .replace("this.log.error(error.message);", "return this.dead.add(\"failed\", job.data);");
    let seen = app(&module, SERVICE, &processor);
    seen.is_not_compared("src/mail.processor.ts:11 Sends dead#failed", "failed");
}

/// The processor may belong to a queue that another app registers. It is no fault by itself.
#[test]
fn a_processor_for_a_queue_that_no_module_registers_is_a_note() {
    let more = "import { Queue, Worker } from \"bullmq\";\nnew Queue(\"stock\").add(\"count\", {});\nnew Worker(\"stock\", async (job) => { await count(job.data); });\n";
    let seen = repo(&[("src/mail.processor.ts", PROCESSOR), ("src/stock.ts", more)]);
    seen.is_not_compared(
        "src/mail.processor.ts:6 Receives mail#welcome",
        "does not show",
    );
}

/// A field that isn't private is a queue for everybody: another class may add to it itself, or hand
/// it on.
#[test]
fn a_queue_that_another_class_uses_through_the_field_stays_open() {
    let two = PROCESSOR.replace(
        "      case \"welcome\"",
        "      case \"late\": return b();\n      case \"welcome\"",
    );
    let of = |use_of_it: &str, service: &str| {
        let other = format!("import {{ share }} from \"queue-tools\";\nexport class Other {{\n  constructor(private readonly mails) {{}}\n  go(x) {{ return {use_of_it}; }}\n}}\n");
        repo(&[
            ("src/mail.module.ts", MODULE),
            ("src/mails.ts", service),
            ("src/other.ts", &other),
            ("src/mail.processor.ts", &two),
        ])
    };
    let open = SERVICE.replace("private readonly mail:", "readonly mail:");
    for use_of_it in ["this.mails.mail.add(x.kind, {})", "share(this.mails.mail)"] {
        let seen = of(use_of_it, &open);
        seen.is_not_compared("src/mail.processor.ts:6 Receives mail#late", "");
    }
    // Nobody else can have a private one.
    assert_eq!(
        of("share(this.mails.other)", SERVICE).differences(),
        ["NobodySends: src/mail.processor.ts:6 Receives mail#late"]
    );
}
