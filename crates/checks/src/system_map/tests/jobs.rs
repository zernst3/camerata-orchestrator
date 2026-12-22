//! Jobs and messages: what runs them, what they do and who sends.

use camerata_api_types::system_map::PartKind;

use super::{linked, map_of, named, open_ends};

#[test]
fn a_schedule_calls_the_address_it_names() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        (
            "vercel.json",
            "{ \"crons\": [\n  { \"path\": \"/api/cron/remind\" },\n  { \"path\": \"/api/gone\" }\n] }",
        ),
        ("app/api/cron/remind/route.ts", "export async function GET() {}"),
    ]);
    assert_eq!(
        linked(&map),
        ["/api/cron/remind calls GET /api/cron/remind @ vercel.json:2 exact"]
    );
    assert_eq!(
        open_ends(&map),
        ["no_code_for_target calls endpoint GET /api/gone @ vercel.json:3 x1"]
    );
}

#[test]
fn a_job_of_the_database_writes_its_tables() {
    let map = map_of(&[(
        "supabase/migrations/1.sql",
        "create table carts (id int);\ncreate table orders (id int);\n\
         select cron.schedule('nightly', '0 3 * * *', $$ delete from carts; select 1 from orders; $$);\n\
         select cron.schedule('hourly', '0 * * * *', 'update public.orders set x = 1');\n\
         select cron.schedule('daily', '0 0 * * *', 'select sweep()');",
    )]);
    let file = "supabase/migrations/1.sql";
    assert_eq!(
        linked(&map),
        [
            format!("hourly writes orders @ {file}:4 exact"),
            format!("nightly reads orders @ {file}:3 exact"),
            format!("nightly writes carts @ {file}:3 exact"),
        ]
    );
    assert_eq!(
        open_ends(&map),
        [format!("action_not_shown calls - - @ {file}:5 x1")]
    );
}

#[test]
fn a_message_goes_from_an_address_to_a_job() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15", "inngest": "4", "bullmq": "5" } }"#),
        (
            "lib/inngest.ts",
            "import { Inngest } from 'inngest';\nexport const inngest = new Inngest({ id: 'shop' });",
        ),
        (
            "jobs/receipt.ts",
            "import { inngest } from '../lib/inngest';\nexport const receipt = inngest.createFunction(\n  \
             { id: 'send-receipt' },\n  { event: 'order/paid' },\n  async ({ step }) => {\n    \
             await fetch('https://api.resend.com/emails');\n    \
             await step.sendEvent('next', { name: 'receipt/sent' });\n  },\n);\n\
             export const nightly = inngest.createFunction({ id: 'nightly' }, { cron: '0 0 * * *' }, async () => {});",
        ),
        (
            "jobs/worker.ts",
            "import { Worker } from 'bullmq';\nnew Worker('emails', async () => {\n  \
             await fetch('https://a.example');\n});",
        ),
        (
            "app/api/pay/route.ts",
            "import { Queue } from 'bullmq';\nimport { inngest } from '../../../lib/inngest';\n\
             const queue = new Queue('emails');\nexport async function POST(req) {\n  \
             await inngest.send({ name: 'order/paid' });\n  await queue.add('one', {});\n  \
             await inngest.send(req.body);\n}",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Job),
        [
            "emails @ jobs/worker.ts:2",
            "nightly @ jobs/receipt.ts:10",
            "send-receipt @ jobs/receipt.ts:2",
        ]
    );
    assert_eq!(
        linked(&map),
        [
            "POST /api/pay sends emails @ app/api/pay/route.ts:6 exact",
            "POST /api/pay sends order/paid @ app/api/pay/route.ts:5 exact",
            "emails calls a.example @ jobs/worker.ts:3 exact",
            "emails handles emails @ jobs/worker.ts:2 exact",
            "send-receipt calls Resend @ jobs/receipt.ts:6 exact",
            "send-receipt handles order/paid @ jobs/receipt.ts:2 exact",
            "send-receipt sends receipt/sent @ jobs/receipt.ts:7 exact",
        ]
    );
    assert_eq!(
        open_ends(&map),
        ["name_built_at_run_time sends message Inngest @ app/api/pay/route.ts:7 x1"]
    );
}

#[test]
fn a_timer_in_the_code_and_a_task_of_a_platform_are_jobs() {
    let map = map_of(&[
        (
            "package.json",
            r#"{ "dependencies": { "node-cron": "3", "@trigger.dev/sdk": "4" } }"#,
        ),
        (
            "src/timer.ts",
            "import cron from 'node-cron';\nimport { sweep } from './sweep';\n\
             cron.schedule('0 * * * *', sweep);",
        ),
        (
            "src/sweep.ts",
            "export async function sweep() {\n  await fetch('https://a.example');\n}",
        ),
        (
            "src/task.ts",
            "import { task } from '@trigger.dev/sdk/v3';\nexport const report = task({\n  \
             id: 'report',\n  run: async () => {\n    await fetch('https://b.example');\n  },\n});",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Job),
        ["0 * * * * @ src/timer.ts:3", "report @ src/task.ts:2"]
    );
    assert_eq!(
        linked(&map),
        [
            "0 * * * * calls a.example @ src/sweep.ts:2 derived",
            "report calls b.example @ src/task.ts:5 exact",
        ]
    );
}

#[test]
fn a_worker_runs_its_scheduled_function_and_two_timers_of_one_time_are_two() {
    let timer = "import cron from 'node-cron';\ncron.schedule('0 0 * * *', () => fetch('https://t.example'));";
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "node-cron": "3" } }"#),
        ("a.ts", timer),
        ("b.ts", timer),
        (
            "mail/wrangler.toml",
            "main = \"./src/index.ts\"\n[triggers]\ncrons = [\"*/5 * * * *\"]",
        ),
        ("mail/package.json", r#"{ "name": "mail" }"#),
        (
            "mail/src/index.ts",
            "export default {\n  async scheduled() {\n    await fetch('https://w.example');\n  },\n  \
             async fetch() {\n    await fetch('https://f.example');\n  },\n};",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Job),
        [
            "*/5 * * * * @ mail/wrangler.toml:3",
            "0 0 * * * @ a.ts:2",
            "0 0 * * * @ b.ts:2",
        ]
    );
    assert_eq!(
        linked(&map),
        [
            "*/5 * * * * calls w.example @ mail/src/index.ts:3 derived",
            "0 0 * * * calls t.example @ a.ts:2 exact",
            "0 0 * * * calls t.example @ b.ts:2 exact",
        ]
    );
    // The address of the worker is not read, and what it uses is said.
    assert_eq!(
        open_ends(&map),
        ["caller_not_shown calls outside_service - @ mail/src/index.ts:6 x1"]
    );
}

#[test]
fn what_a_job_does_is_not_done_by_the_address_that_registers_it() {
    let route = "import cron from 'node-cron';\nexport async function GET() {\n  \
                 cron.schedule('0 3 * * *', () => fetch('https://job.example/x'));\n  \
                 return fetch('https://own.example/y');\n}";
    let map = map_of(&[
        (
            "package.json",
            r#"{ "dependencies": { "next": "15", "node-cron": "3" } }"#,
        ),
        ("app/api/a/route.ts", route),
    ]);
    assert_eq!(
        linked(&map),
        [
            "0 3 * * * calls job.example @ app/api/a/route.ts:3 exact",
            "GET /api/a calls own.example @ app/api/a/route.ts:4 exact",
        ]
    );
}

#[test]
fn what_a_workflow_runs_is_said_to_be_not_shown() {
    let flow = "name: Nightly\non:\n  schedule:\n    - cron: '0 3 * * *'\njobs:\n  a:\n    steps:\n      - run: ./sweep.sh\n";
    let map = map_of(&[(".github/workflows/nightly.yml", flow)]);
    assert_eq!(
        open_ends(&map),
        ["action_not_shown calls - - @ .github/workflows/nightly.yml:4 x1"]
    );
}
